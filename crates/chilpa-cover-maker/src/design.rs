//! What is drawn behind a cover that is only its title. Every color is one
//! a large title can be read over, wherever it stands.
use crate::colors::{beneath, quieter};
use crate::recipe::{Design, Palette};
use serde::Serialize;

/// A rectangle, in parts of the side: a circle when `round` is half of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mark {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub round: f32,
    /// Degrees, around its middle.
    pub turn: f32,
    /// How thick its outline is; without one it is solid.
    pub line: f32,
    pub color: String,
}

fn solid(x: f32, y: f32, w: f32, h: f32, color: &str) -> Mark { Mark { x, y, w, h, round: 0.0, turn: 0.0, line: 0.0, color: color.into() } }

fn circle(x: f32, y: f32, side: f32, color: &str) -> Mark { Mark { round: side / 2.0, ..solid(x - side / 2.0, y - side / 2.0, side, side, color) } }

/// `seed` is where it stands or which way it goes.
pub(crate) fn marks(design: Design, palette: &Palette, seed: usize) -> Vec<Mark> {
    let strong = beneath(palette);
    let soft = quieter(&strong, palette);
    let (strong, soft) = (strong.as_str(), soft.as_str());
    let tone = |at: usize| if at % 2 == 0 { strong } else { soft };
    let spot = [(0.62, 0.18), (0.2, 0.78), (0.82, 0.74), (0.3, 0.2)][seed % 4];
    match design {
        Design::Circle => vec![circle(spot.0, spot.1, 0.76, strong)],
        Design::Rings => (0..6).map(|ring| Mark { line: 0.045, ..circle(spot.0, spot.1, 1.5 - ring as f32 * 0.25, tone(ring)) }).collect(),
        Design::Sun => {
            // The ground comes up over it in bars, wider towards the bottom.
            let x = [0.5, 0.36, 0.64][seed % 3];
            let bars = (0..5).map(|bar| { let bar = bar as f32; solid(0.0, 0.5 + bar * 0.085, 1.0, 0.012 + bar * 0.011, &palette.bg) });
            std::iter::once(circle(x, 0.5, 0.84, strong)).chain(bars).collect()
        }
        Design::Stripes => {
            let turn = [35.0, -35.0, 0.0, 90.0][seed % 4];
            (0..5).map(|stripe| Mark { turn, ..solid(-0.5, -0.36 + stripe as f32 * 0.36, 2.0, 0.18, tone(stripe)) }).collect()
        }
        Design::Dots => (0..49).map(|dot| {
            let (column, row) = (dot % 7, dot / 7);
            // Larger towards one corner.
            let (far, down) = (if seed % 2 == 0 { column } else { 6 - column }, if seed / 2 % 2 == 0 { row } else { 6 - row });
            circle((column as f32 + 0.5) / 7.0, (row as f32 + 0.5) / 7.0, 0.02 + (far + down) as f32 * 0.009, strong)
        }).collect(),
        Design::Blocks => {
            let wide = [0.62, 0.38, 0.5][seed % 3];
            vec![solid(0.0, 0.0, wide, 0.56, strong), solid(wide, 0.56, 1.0 - wide, 0.44, soft), circle(wide, 0.56, 0.34, &palette.bg)]
        }
        Design::Arches => {
            let x = [0.5, 0.3, 0.7][seed % 3];
            (0..4).map(|arch| {
                let wide = 0.96 - arch as f32 * 0.24;
                let color = [strong, soft, strong, &palette.bg][arch];
                Mark { round: wide / 2.0, ..solid(x - wide / 2.0, 0.16 + arch as f32 * 0.12, wide, 1.6, color) }
            }).collect()
        }
        Design::Flat => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_design_is_its_own_and_uses_only_colors_a_title_is_read_over() {
        for palette in crate::fallback() {
            let strong = beneath(&palette);
            let allowed = [quieter(&strong, &palette), strong, palette.bg.clone()];
            let all = Design::ALL.map(|design| marks(design, &palette, 0));
            for (at, drawn) in all.iter().enumerate() {
                assert_eq!(drawn.is_empty(), Design::ALL[at] == Design::Flat);
                assert!(drawn.iter().all(|mark| allowed.contains(&mark.color)));
                assert!(all.iter().skip(at + 1).all(|other| other != drawn), "{:?}", Design::ALL[at]);
            }
        }
    }
}
