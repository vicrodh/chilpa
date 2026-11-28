//! The cloud's layout: words on a spiral, the largest at the centre.
//!
//! The window measures each word once, as its advance per pixel of font
//! size at the regular and the bold weight, and this places them in the
//! area it has. A word that does not fit is not shrunk to fit: it is left
//! out and counted, and "View all" shows it. Plain arithmetic, a few
//! milliseconds for a hundred words, and the same answer for the same input.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Word {
    pub id: i64,
    /// Advance width per pixel of font size, at the regular weight.
    pub unit: f64,
    /// The same at the bold weight.
    pub bold: f64,
    /// What it weighs: its uses, or the tracks it shares with the pick.
    pub value: f64,
    pub picked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Placed {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub size: f64,
    pub weight: i32,
    pub shown: bool,
    /// Picked something it shares nothing with.
    pub faded: bool,
}

const SMALLEST: f64 = 13.0;
const FADED: f64 = 12.0;
const LINE: f64 = 1.12;
const GAP: f64 = 4.0;
const STEPS: usize = 12_000;
const TURN: f64 = 0.07;
const RISE: f64 = 0.055;

fn start(id: i64) -> f64 {
    (id.unsigned_abs().wrapping_mul(2_654_435_761) % 628) as f64 / 100.0
}

/// Places the words in `width` by `height`. Picked words go first and
/// largest; the rest by weight. Positions are the top-left corners.
pub fn pack(words: &[Word], width: f64, height: f64) -> Vec<Placed> {
    let picked = words.iter().filter(|word| word.picked).count();
    let biggest = (height * 0.17).round().clamp(24.0, 64.0);
    let top = if picked > 0 { biggest - 14.0 } else { biggest };
    let most = words.iter().filter(|word| !word.picked).map(|word| word.value).fold(0.0, f64::max).max(1.0);
    let mut sized: Vec<Placed> = words
        .iter()
        .map(|word| {
            let size = if word.picked {
                if picked > 1 { (biggest * 0.82).round() } else { biggest }
            } else if picked > 0 && word.value <= 0.0 {
                FADED
            } else {
                (SMALLEST + (top - SMALLEST) * (word.value.max(0.0) / most).powf(0.85)).round()
            };
            let weight = if word.picked { 700 } else if size >= 30.0 { 600 } else { 500 };
            let unit = if weight >= 600 && word.bold > 0.0 { word.bold } else { word.unit };
            Placed {
                id: word.id,
                x: 0.0,
                y: 0.0,
                width: (unit * size).ceil() + GAP,
                height: (size * LINE).ceil(),
                size,
                weight,
                shown: false,
                faded: picked > 0 && !word.picked && word.value <= 0.0,
            }
        })
        .collect();
    if width <= 0.0 || height <= 0.0 {
        return sized;
    }
    let mut order: Vec<usize> = (0..sized.len()).collect();
    order.sort_by(|a, b| {
        let (a, b) = (&words[*a], &words[*b]);
        b.picked.cmp(&a.picked).then(b.value.total_cmp(&a.value)).then(a.id.cmp(&b.id))
    });
    let aspect = (width / height) * 0.9;
    let mut taken: Vec<(f64, f64, f64, f64)> = Vec::new();
    for at in order {
        let word = &mut sized[at];
        if word.width > width || word.height > height {
            continue;
        }
        let first = start(word.id);
        for step in 0..STEPS {
            let angle = first + step as f64 * TURN;
            let radius = step as f64 * RISE;
            let x = (width / 2.0 + radius * angle.cos() * aspect - word.width / 2.0).round();
            let y = (height / 2.0 + radius * angle.sin() - word.height / 2.0).round();
            if x < 0.0 || y < 0.0 || x + word.width > width || y + word.height > height {
                continue;
            }
            let clear = taken.iter().all(|(left, top, wide, tall)| x >= left + wide || x + word.width <= *left || y >= top + tall || y + word.height <= *top);
            if clear {
                word.x = x;
                word.y = y;
                word.shown = true;
                taken.push((x, y, word.width, word.height));
                break;
            }
        }
    }
    sized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(n: i64) -> Vec<Word> {
        (1..=n).map(|id| Word { id, unit: 0.5 + (id % 5) as f64 * 0.1, bold: 0.6 + (id % 5) as f64 * 0.1, value: (n - id + 1) as f64 * 3.0, picked: false }).collect()
    }

    fn overlap(a: &Placed, b: &Placed) -> bool {
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
    }

    #[test]
    fn no_two_shown_words_touch_and_all_stay_inside() {
        let placed = pack(&words(55), 940.0, 266.0);
        let shown: Vec<&Placed> = placed.iter().filter(|w| w.shown).collect();
        assert!(shown.len() > 20, "most of them fit: {}", shown.len());
        for (i, a) in shown.iter().enumerate() {
            assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.width <= 940.0 && a.y + a.height <= 266.0);
            for b in &shown[i + 1..] {
                assert!(!overlap(a, b), "{} and {} touch", a.id, b.id);
            }
        }
    }

    #[test]
    fn the_same_words_land_in_the_same_places() {
        assert_eq!(pack(&words(30), 800.0, 300.0), pack(&words(30), 800.0, 300.0));
    }

    #[test]
    fn a_picked_word_is_the_largest_and_sits_at_the_centre() {
        let mut list = words(30);
        list[20].picked = true;
        list[20].value = 10.0;
        for word in list.iter_mut().skip(25) {
            word.value = 0.0;
        }
        let placed = pack(&list, 800.0, 300.0);
        let chosen = placed.iter().find(|w| w.id == 21).unwrap();
        assert!(chosen.shown && chosen.weight == 700);
        assert!(placed.iter().all(|w| w.size <= chosen.size));
        let (cx, cy) = (chosen.x + chosen.width / 2.0, chosen.y + chosen.height / 2.0);
        assert!((cx - 400.0).abs() < 40.0 && (cy - 150.0).abs() < 20.0, "at the centre: {cx}, {cy}");
        assert!(placed.iter().filter(|w| w.id > 25).all(|w| w.faded && w.size == 12.0), "what shares nothing is small and faded");
    }

    #[test]
    fn what_does_not_fit_is_left_out_not_shrunk() {
        let placed = pack(&words(200), 400.0, 120.0);
        assert!(placed.iter().any(|w| !w.shown), "two hundred words do not fit there");
        assert!(placed.iter().filter(|w| !w.shown).all(|w| w.size >= 13.0));
        assert!(pack(&words(5), 0.0, 100.0).iter().all(|w| !w.shown), "no room, nothing shown");
    }
}
