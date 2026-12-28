//! What a cover is made of, as it is kept to edit it again.
use serde::{Deserialize, Serialize};

/// The form this version writes. One from a newer version is not read: it
/// may ask for what this one cannot draw.
const VERSION: u32 = 1;
/// The longest title drawn, in characters.
const TITLE: usize = 120;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub version: u32,
    pub layout: Layout,
    /// The pictures used, as their paths, in their order.
    pub covers: Vec<String>,
    /// The ones the listener brought, which nothing else offers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
    pub title: String,
    pub font: Font,
    pub place: Place,
    pub palette: Palette,
    pub finish: Finish,
    /// Which of a layout's own variations: the corner of the large one, the
    /// record on top, the place of the circle.
    pub seed: u32,
    /// What is behind a cover that is only its title.
    #[serde(default)]
    pub design: Design,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Design { #[default] Circle, Rings, Sun, Stripes, Dots, Blocks, Arches, Flat }

impl Design {
    pub const ALL: [Self; 8] = [Self::Circle, Self::Rings, Self::Sun, Self::Stripes, Self::Dots, Self::Blocks, Self::Arches, Self::Flat];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout { Grid, Wall, Lead, Strips, Fan, Records, Full, Type }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Font { Poster, Clean, Serif, Wide, Marker }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place { Off, Top, Center, Bottom }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Finish { Original, Mono, Duotone, Faded }

/// The ground, the title over it and the one color that stands out, as
/// `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette { pub bg: String, pub ink: String, pub hot: String }

impl Layout {
    pub const ALL: [Self; 8] = [Self::Grid, Self::Wall, Self::Lead, Self::Strips, Self::Fan, Self::Records, Self::Full, Self::Type];

    /// The fewest covers it is worth drawing with.
    pub fn least(self) -> usize {
        match self {
            Self::Wall => 5,
            Self::Lead => 3,
            Self::Grid => 2,
            Self::Strips | Self::Fan | Self::Records | Self::Full => 1,
            Self::Type => 0,
        }
    }

    /// The ones `covers` pictures are enough for, in their order.
    pub fn fitting(covers: usize) -> Vec<Self> {
        Self::ALL.into_iter().filter(|layout| layout.least() <= covers).collect()
    }
}

impl Palette {
    pub fn new(bg: &str, ink: &str, hot: &str) -> Self { Self { bg: bg.into(), ink: ink.into(), hot: hot.into() } }
}

impl Recipe {
    pub fn new(layout: Layout, covers: Vec<String>, title: &str, palette: Palette) -> Self {
        Self { version: VERSION, layout, covers, added: Vec::new(), title: title.into(), font: Font::Poster, place: Place::Bottom, palette, finish: Finish::Original, seed: 0, design: Design::default() }
    }

    /// The recipe written before, or `None` when it is damaged or from a
    /// newer version.
    pub fn read(text: &str) -> Option<Self> {
        let recipe: Self = serde_json::from_str(text).ok()?;
        let colors = [&recipe.palette.bg, &recipe.palette.ink, &recipe.palette.hot];
        (recipe.version == VERSION && colors.into_iter().all(|color| crate::colors::bytes(color).is_some())).then_some(recipe)
    }

    pub fn written(&self) -> String { serde_json::to_string(self).unwrap_or_default() }

    /// The title as it is drawn: in one line, and no longer than a cover holds.
    pub(crate) fn words(&self) -> String {
        self.title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(TITLE).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipe_reads_back_as_it_was_written() {
        for layout in Layout::ALL {
            let mut recipe = Recipe::new(layout, vec!["/a b/ñ.jpg".into()], "Night \"Drive\"", Palette::new("#2b1055", "#ffe3a8", "#ff7a59"));
            recipe.finish = Finish::Duotone;
            recipe.seed = 41;
            assert_eq!(Recipe::read(&recipe.written()), Some(recipe));
        }
    }

    #[test]
    fn a_recipe_from_before_the_designs_reads_with_the_circle_it_had() {
        let mut recipe = Recipe::new(Layout::Type, Vec::new(), "Night", Palette::new("#2b1055", "#ffe3a8", "#ff7a59"));
        let before = recipe.written().replace(",\"design\":\"circle\"", "");
        assert!(!before.contains("design") && !before.contains("added"));
        assert_eq!(Recipe::read(&before), Some(recipe.clone()));
        recipe.design = Design::Arches;
        recipe.added = vec!["/mine.jpg".into()];
        assert_eq!(Recipe::read(&recipe.written()), Some(recipe));
    }

    #[test]
    fn a_damaged_recipe_or_one_from_a_newer_version_is_none() {
        let mut recipe = Recipe::new(Layout::Fan, Vec::new(), "", Palette::new("#2b1055", "#ffe3a8", "#ff7a59"));
        assert_eq!(Recipe::read(""), None);
        assert_eq!(Recipe::read(&recipe.written()[..40]), None);
        recipe.palette.hot = "red".into();
        assert_eq!(Recipe::read(&recipe.written()), None, "a color it cannot read");
        recipe.palette.hot = "#ff7a59".into();
        recipe.version = 2;
        assert_eq!(Recipe::read(&recipe.written()), None);
    }

    #[test]
    fn only_the_layouts_the_covers_are_enough_for_are_offered() {
        assert_eq!(Layout::fitting(0), [Layout::Type]);
        assert_eq!(Layout::fitting(3).len(), 7);
        assert!(!Layout::fitting(3).contains(&Layout::Wall));
        assert_eq!(Layout::fitting(5), Layout::ALL);
    }
}
