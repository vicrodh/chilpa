//! How large a title is and where its lines break. The widths are close to
//! each face's own, a little over; whoever draws narrows a line that still
//! comes out wider.
use crate::recipe::Font;
use serde::Serialize;

/// The width a line may take, between the margins.
pub(crate) const WIDTH: f32 = 0.86;
pub(crate) const MARGIN: f32 = 0.07;
/// The smallest a title is drawn.
const SMALLEST: f32 = 0.04;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Title {
    pub lines: Vec<String>,
    /// The size of the letters and the height of a line.
    pub size: f32,
    pub line: f32,
    /// Between letters, in parts of their size.
    pub spacing: f32,
    pub font: Font,
    /// Where the first line starts.
    pub y: f32,
    pub centered: bool,
    /// What it is drawn over: from `fill_y`, `fill_h` high.
    pub fill: Fill,
    pub fill_y: f32,
    pub fill_h: f32,
}

/// `Band` is the ground, solid; `Veil` the ground, see-through; the fades go
/// from the ground to nothing, away from the edge the title is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fill { None, Band, Veil, FadeUp, FadeDown }

/// How a face measures: a letter's width, a line's height and the space
/// between letters, in parts of the size; and whether it is all capitals.
struct Face { width: f32, line: f32, spacing: f32, capitals: bool }

fn face(font: Font) -> Face {
    let (width, line, spacing, capitals) = match font {
        Font::Clean => (0.62, 1.0, -0.03, false),
        Font::Poster => (0.47, 1.08, 0.0, true),
        Font::Serif => (0.53, 1.0, -0.01, false),
        Font::Wide => (0.8, 1.08, -0.03, false),
        Font::Marker => (0.66, 1.08, 0.0, false),
    };
    Face { width, line, spacing, capitals }
}

/// A title in its lines, before it has a place.
pub(crate) struct Set { pub lines: Vec<String>, pub size: f32, pub line: f32, pub spacing: f32 }

impl Set {
    pub fn height(&self) -> f32 { self.lines.len() as f32 * self.size * self.line }
}

/// The scripts written without spaces, whose letters are as wide as tall and
/// break between any two.
fn wide(letter: char) -> bool {
    matches!(letter, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}' | '\u{20000}'..='\u{3ffff}')
}

fn width(text: &str, face: &Face) -> f32 { text.chars().map(|letter| if wide(letter) { 1.0 } else { face.width }).sum() }

/// What a line never breaks inside, and whether a space goes before it.
/// With `anywhere`, every letter can end a line.
fn pieces(title: &str, anywhere: bool) -> Vec<(String, bool)> {
    let mut pieces: Vec<(String, bool)> = Vec::new();
    for word in title.split_whitespace() {
        let mut before = None;
        for letter in word.chars() {
            let joins = before.is_some_and(|before| !anywhere && !wide(before) && !wide(letter));
            match pieces.last_mut().filter(|_| joins) {
                Some((piece, _)) => piece.push(letter),
                None => pieces.push((letter.into(), before.is_none())),
            }
            before = Some(letter);
        }
    }
    pieces
}

fn wrapped(pieces: &[(String, bool)], widest: f32, face: &Face) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for (piece, spaced) in pieces {
        let more = if *spaced { format!(" {piece}") } else { piece.clone() };
        match lines.last_mut().filter(|line| width(line, face) + width(&more, face) <= widest) {
            Some(line) => line.push_str(&more),
            None => lines.push(piece.clone()),
        }
    }
    lines
}

/// The title as large as it fits: at most `largest`, in `tallest` of height.
/// A word too long for a line is broken only when no size takes it whole.
pub(crate) fn set(title: &str, font: Font, largest: f32, tallest: f32) -> Set {
    let face = face(font);
    let title = if face.capitals { title.to_uppercase() } else { title.to_string() };
    let made = |lines, size| Set { lines, size, line: face.line, spacing: face.spacing };
    for anywhere in [false, true] {
        let pieces = pieces(&title, anywhere);
        let mut size = largest;
        while size > SMALLEST {
            let lines = wrapped(&pieces, WIDTH / size, &face);
            if lines.iter().all(|line| width(line, &face) * size <= WIDTH) && lines.len() as f32 * size * face.line <= tallest {
                return made(lines, size);
            }
            size *= 0.95;
        }
    }
    let mut lines = wrapped(&pieces(&title, true), WIDTH / SMALLEST, &face);
    let most = (tallest / (SMALLEST * face.line)) as usize;
    if lines.len() > most {
        lines.truncate(most.max(1));
        if let Some(last) = lines.last_mut() {
            last.pop();
            last.push('…');
        }
    }
    made(lines, SMALLEST)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits(title: &str, font: Font) -> Set {
        let set = set(title, font, 0.17, 0.3);
        for line in &set.lines {
            assert!(width(line, &face(font)) * set.size <= WIDTH + 0.001, "{line:?} at {}", set.size);
        }
        assert!(set.height() <= 0.301, "{title:?}: {}", set.height());
        set
    }

    #[test]
    fn a_short_title_is_as_large_as_it_can_be_and_a_long_one_breaks_between_words() {
        assert_eq!(fits("Low", Font::Clean).size, 0.17);
        let long = fits("Songs for a long way home", Font::Poster);
        assert!(long.lines.len() > 1);
        assert_eq!(long.lines.join(" "), "SONGS FOR A LONG WAY HOME");
    }

    #[test]
    fn a_title_without_spaces_breaks_where_its_script_does() {
        let set = fits("夜のドライブと海の近くの静かな部屋", Font::Serif);
        assert!(set.lines.len() > 1);
        assert_eq!(set.lines.concat(), "夜のドライブと海の近くの静かな部屋");
        assert_eq!(fits("夜 Drive", Font::Clean).lines.join(" "), "夜 Drive");
    }

    #[test]
    fn a_word_longer_than_a_line_is_broken_and_nothing_of_it_is_lost() {
        let word = "a".repeat(60);
        assert_eq!(fits(&word, Font::Wide).lines.concat(), word);
        let long = "unending ".repeat(13);
        fits(long.trim(), Font::Wide);
    }
}
