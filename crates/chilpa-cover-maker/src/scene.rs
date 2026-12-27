//! Where each piece of a cover goes. Every measure is a part of the side,
//! from the top left, so one scene draws at any size.
use crate::recipe::{Finish, Layout, Place, Recipe};
use crate::title::{self, Fill, Title, MARGIN};
use serde::Serialize;

/// The least a band takes: a third of the cover, so the rows of a wall end
/// where it starts.
const BAND: f32 = 0.334;
const BAND_MARGIN: f32 = 0.045;
/// What a fade adds past its title before it is gone.
const FADE: f32 = 0.2;
const THIRD: f32 = 0.33334;
/// A third, and a hair more: two tiles side by side leave no line between.
const TILE: f32 = 0.336;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Scene {
    pub bg: String,
    pub ink: String,
    pub hot: String,
    pub finish: Finish,
    /// The darkest and the lightest color, which a duotone runs between.
    pub dark: String,
    pub light: String,
    /// The ground let through, for what a title sits on: `#AARRGGBB`.
    pub soft: String,
    pub veil: String,
    pub clear: String,
    pub shadow: String,
    /// The circle behind a cover that is only its title.
    pub circle: Option<Circle>,
    /// In the order they are drawn.
    pub tiles: Vec<Tile>,
    pub title: Option<Title>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Circle { pub x: f32, pub y: f32, pub side: f32, pub color: String }

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tile {
    pub cover: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub shape: Shape,
    /// Degrees, around a point below its middle.
    pub turn: f32,
    /// Which part of a cover wider than its tile shows, from left to right.
    pub focus: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape { Square, Slanted, Disc, Card }

struct Tiles<'a> { covers: &'a [String], placed: Vec<Tile> }

impl Tiles<'_> {
    /// Puts a cover there; past the last one they start over.
    fn put(&mut self, cover: usize, x: f32, y: f32, w: f32, h: f32, shape: Shape) {
        let Some(cover) = self.covers.get(cover % self.covers.len().max(1)) else { return };
        self.placed.push(Tile { cover: cover.clone(), x, y, w, h, shape, turn: 0.0, focus: 0.5 });
    }
}

pub fn scene(recipe: &Recipe) -> Scene {
    let words = recipe.words();
    let place = if words.is_empty() { Place::Off } else { recipe.place };
    let (largest, tallest) = match recipe.layout {
        Layout::Type => (0.42, 0.84),
        Layout::Full => (0.3, 0.58),
        _ => (0.17, 0.3),
    };
    let set = (place != Place::Off).then(|| title::set(&words, recipe.font, largest, tallest));
    let tall = set.as_ref().map_or(0.0, title::Set::height);
    let mut tiles = Tiles { covers: &recipe.covers, placed: Vec::new() };
    let (count, seed) = (recipe.covers.len(), recipe.seed as usize);
    match recipe.layout {
        Layout::Grid => grid(&mut tiles, count, place),
        Layout::Wall => (0..9).for_each(|i| tiles.put(i, (i % 3) as f32 * THIRD, (i / 3) as f32 * THIRD, TILE, TILE, Shape::Square)),
        Layout::Lead => lead(&mut tiles, place, seed),
        Layout::Strips => for i in 0..5 {
            tiles.put(i, -0.2 + i as f32 * 0.25, 0.0, 0.44, 1.0, Shape::Slanted);
            // The same cover in two strips shows two parts of it.
            if let Some(tile) = tiles.placed.last_mut().filter(|_| count < 3) { tile.focus = i as f32 * 0.25; }
        },
        Layout::Fan => fan(&mut tiles, count, place, tall, seed),
        Layout::Records => records(&mut tiles, count, place, seed),
        Layout::Full => tiles.put(seed, 0.0, 0.0, 1.0, 1.0, Shape::Square),
        Layout::Type => {}
    }
    let palette = &recipe.palette;
    let mut tones = [&palette.bg, &palette.hot, &palette.ink];
    tones.sort_by(|a, b| crate::colors::light(a).total_cmp(&crate::colors::light(b)));
    let through = |alpha: &str| format!("#{alpha}{}", palette.bg.trim_start_matches('#'));
    let spot = [(0.62, 0.18), (0.2, 0.78), (0.82, 0.74), (0.3, 0.2)][seed % 4];
    Scene {
        bg: palette.bg.clone(),
        ink: palette.ink.clone(),
        hot: palette.hot.clone(),
        finish: recipe.finish,
        dark: tones[0].clone(),
        light: tones[2].clone(),
        soft: through("bd"),
        veil: through("75"),
        clear: through("00"),
        shadow: "#66000000".into(),
        circle: (recipe.layout == Layout::Type).then(|| Circle { x: spot.0 - 0.38, y: spot.1 - 0.38, side: 0.76, color: crate::colors::beneath(palette) }),
        tiles: tiles.placed,
        title: set.map(|set| placed(set, recipe, place, tall)),
    }
}

/// Four to a cover. Its rows leave the band the title takes.
fn grid(tiles: &mut Tiles<'_>, count: usize, place: Place) {
    for i in 0..4 {
        let row = (i / 2) as f32;
        let (y, h) = match place {
            Place::Off => (row * 0.5, 0.502),
            Place::Top => (THIRD + row * THIRD, TILE),
            Place::Center => (row * 0.66667, TILE),
            Place::Bottom => (row * THIRD, TILE),
        };
        // With fewer than four, no cover is beside itself.
        let cover = match (count, i) { (4.., i) => i, (3, 3) => 2, (_, i) => [0, 1, 1, 0][i] };
        tiles.put(cover, (i % 2) as f32 * 0.5, y, 0.502, h, Shape::Square);
    }
}

/// One cover as large as four, away from the title's band, and five around.
fn lead(tiles: &mut Tiles<'_>, place: Place, seed: usize) {
    let (right, low) = (seed % 2, usize::from(place == Place::Top));
    tiles.put(0, right as f32 * THIRD, low as f32 * THIRD, 0.668, 0.668, Shape::Square);
    let mut next = 1;
    for i in 0..9 {
        let (x, y) = (i % 3, i / 3);
        if (right..right + 2).contains(&x) && (low..low + 2).contains(&y) { continue; }
        tiles.put(next, x as f32 * THIRD, y as f32 * THIRD, TILE, TILE, Shape::Square);
        next += 1;
    }
}

/// Up to five cards held by a hand, the middle one on top, in the room the
/// title leaves.
fn fan(tiles: &mut Tiles<'_>, count: usize, place: Place, tall: f32, seed: usize) {
    let cards = count.min(5);
    let titled = matches!(place, Place::Top | Place::Bottom);
    let room = 1.0 - if titled { tall + 0.09 } else { 0.0 };
    let side = if cards == 1 { (room * 0.74).min(0.62) } else { (room * 0.66).min(0.48) };
    let middle = match place { Place::Top => 1.0 - room / 2.0 - 0.02, Place::Bottom => room / 2.0, _ => 0.48 };
    let from_middle = |card: usize| card as f32 - (cards as f32 - 1.0) / 2.0;
    let mut order: Vec<usize> = (0..cards).collect();
    order.sort_by(|a, b| from_middle(*b).abs().total_cmp(&from_middle(*a).abs()).then(a.cmp(b)));
    for card in order {
        tiles.put(card, 0.5 - side / 2.0, middle - side / 2.0, side, side, Shape::Card);
        if let Some(tile) = tiles.placed.last_mut() {
            tile.turn = if cards > 1 { from_middle(card) * 13.0 } else if seed % 2 == 1 { -7.0 } else { 7.0 };
        }
    }
}

/// Records with a cover for a label, away from the title's band.
fn records(tiles: &mut Tiles<'_>, count: usize, place: Place, seed: usize) {
    let up = match place { Place::Bottom => -0.14, Place::Top => 0.14, _ => 0.0 };
    let spots: Vec<(f32, f32, f32)> = match count {
        0 => return,
        1 => vec![(0.14, 0.14 + up * 0.9, 0.72)],
        2 | 3 => [(-0.16, -0.08 + up, 0.66), (0.5, 0.02 + up, 0.66), (0.18, 0.34 + up, 0.66)][..count].to_vec(),
        _ => vec![(-0.15, -0.13 + up, 0.58), (0.58, -0.1 + up, 0.56), (-0.18, 0.56 + up, 0.58), (0.6, 0.54 + up, 0.58), (0.2, 0.21 + up, 0.62)],
    };
    for (i, (x, y, side)) in spots.into_iter().enumerate() {
        tiles.put(i + seed % count, x, y, side, side, Shape::Disc);
    }
}

fn placed(set: title::Set, recipe: &Recipe, place: Place, tall: f32) -> Title {
    let layout = recipe.layout;
    let banded = matches!(layout, Layout::Grid | Layout::Wall | Layout::Lead | Layout::Records);
    let grounded = matches!(layout, Layout::Fan | Layout::Type);
    let (fill, fill_y, fill_h, y) = if banded {
        let h = (tall + BAND_MARGIN * 2.0).max(BAND);
        let top = match place {
            Place::Top => 0.0,
            // The large cover of a lead is never under it.
            Place::Center if layout != Layout::Lead => (1.0 - h) / 2.0,
            _ => 1.0 - h,
        };
        (Fill::Band, top, h, top + (h - tall) / 2.0)
    } else {
        let y = match place { Place::Top => MARGIN, Place::Bottom => 1.0 - MARGIN - tall, _ => (1.0 - tall) / 2.0 };
        let reach = tall + MARGIN * 2.0 + FADE;
        match place {
            Place::Center if layout != Layout::Type => (Fill::Veil, 0.0, 1.0, y),
            _ if grounded => (Fill::None, 0.0, 0.0, y),
            Place::Top => (Fill::FadeDown, 0.0, reach, y),
            _ => (Fill::FadeUp, 1.0 - reach, reach, y),
        }
    };
    Title { lines: set.lines, size: set.size, line: set.line, spacing: set.spacing, font: recipe.font, y, centered: place == Place::Center && layout != Layout::Type, fill, fill_y, fill_h }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Palette;

    fn recipe(layout: Layout, covers: usize, place: Place) -> Recipe {
        let covers = (0..covers).map(|i| format!("/{i}.jpg")).collect();
        let mut recipe = Recipe::new(layout, covers, "Night Drive", Palette::new("#2b1055", "#ffe3a8", "#ff7a59"));
        recipe.place = place;
        recipe
    }
    const PLACES: [Place; 3] = [Place::Top, Place::Center, Place::Bottom];

    #[test]
    fn the_band_takes_a_third_and_leaves_the_covers_of_a_grid_whole() {
        for place in PLACES {
            let made = scene(&recipe(Layout::Grid, 4, place));
            let title = made.title.unwrap();
            assert_eq!(title.fill, Fill::Band);
            assert!(title.fill_h >= 0.334);
            assert_eq!(made.tiles.len(), 4);
            for tile in &made.tiles {
                let under = (tile.y + tile.h).min(title.fill_y + title.fill_h) - tile.y.max(title.fill_y);
                assert!(under < 0.01, "{place:?}: {tile:?}");
            }
        }
    }

    #[test]
    fn the_large_cover_of_a_lead_is_never_under_the_title() {
        for place in PLACES {
            for seed in 0..4 {
                let mut lead = recipe(Layout::Lead, 6, place);
                lead.seed = seed;
                let made = scene(&lead);
                let (large, title) = (&made.tiles[0], made.title.unwrap());
                let under = (large.y + large.h).min(title.fill_y + title.fill_h) - large.y.max(title.fill_y);
                assert!(under < 0.01, "{place:?} {seed}");
                assert_eq!(made.tiles.len(), 6);
            }
        }
    }

    #[test]
    fn the_fan_makes_room_for_its_title() {
        for title in ["Night Drive", "Songs for a very long way home in the rain"] {
            for covers in [1, 2, 5, 9] {
                for place in [Place::Top, Place::Bottom] {
                    let mut fan = recipe(Layout::Fan, covers, place);
                    fan.title = title.into();
                    let made = scene(&fan);
                    let text = made.title.unwrap();
                    assert_eq!(made.tiles.len(), covers.min(5));
                    let front = made.tiles.last().unwrap();
                    let clear = if place == Place::Top { front.y >= text.y + text.lines.len() as f32 * text.size * text.line - 0.001 } else { front.y + front.h <= text.y + 0.001 };
                    assert!(clear, "{title} {covers} {place:?}");
                }
            }
        }
    }

    #[test]
    fn a_blank_title_or_none_wanted_draws_nothing_over_the_covers() {
        let mut blank = recipe(Layout::Wall, 9, Place::Bottom);
        blank.title = "  \n ".into();
        assert_eq!(scene(&blank).title, None);
        assert_eq!(scene(&recipe(Layout::Wall, 9, Place::Off)).title, None);
        let grid = scene(&recipe(Layout::Grid, 4, Place::Off));
        assert!(grid.tiles.iter().all(|tile| tile.h > 0.5), "the four take the whole cover");
    }

    #[test]
    fn few_covers_start_over_and_none_draws_only_the_ground() {
        let two = scene(&recipe(Layout::Grid, 2, Place::Off));
        let order: Vec<&str> = two.tiles.iter().map(|tile| tile.cover.as_str()).collect();
        assert_eq!(order, ["/0.jpg", "/1.jpg", "/1.jpg", "/0.jpg"], "no cover beside itself");
        for layout in Layout::ALL {
            assert!(scene(&recipe(layout, 0, Place::Bottom)).tiles.is_empty(), "{layout:?}");
        }
        assert!(scene(&recipe(Layout::Type, 0, Place::Center)).circle.is_some());
    }

    #[test]
    fn a_duotone_runs_from_the_darkest_color_to_the_lightest() {
        let mut paper = recipe(Layout::Full, 1, Place::Off);
        paper.palette = Palette::new("#f2e6cf", "#17324d", "#e4472b");
        let made = scene(&paper);
        assert_eq!((made.dark.as_str(), made.light.as_str()), ("#17324d", "#f2e6cf"));
    }
}
