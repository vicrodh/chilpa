//! The choices made for the listener: the cover it opens with, another one,
//! and one made before over the covers there are now.
use crate::recipe::{Design, Finish, Font, Layout, Palette, Place, Recipe};

/// The most covers one starts with: what a wall shows.
const STARTS: usize = 9;

/// A cover already made, to start from.
pub fn first(title: &str, covers: &[String], palettes: &[Palette]) -> Recipe {
    let layout = match covers.len() { 0 => Layout::Type, 1 => Layout::Full, 2 => Layout::Records, _ => Layout::Lead };
    let covers = covers.iter().take(STARTS).cloned().collect();
    Recipe::new(layout, covers, title, palettes.first().cloned().unwrap_or_else(|| crate::fallback().remove(0)))
}

/// Another cover with the same title and the same pictures. A title taken
/// away stays away.
pub fn shuffled(recipe: &Recipe, palettes: &[Palette], random: u64) -> Recipe {
    let mut chance = Chance(random);
    let mut next = recipe.clone();
    next.layout = chance.other(&Layout::fitting(recipe.covers.len()), &recipe.layout);
    next.palette = chance.other(palettes, &recipe.palette);
    next.font = chance.other(&[Font::Poster, Font::Clean, Font::Serif, Font::Wide, Font::Marker], &recipe.font);
    next.design = chance.other(&Design::ALL, &recipe.design);
    if recipe.place != Place::Off {
        next.place = chance.one(&[Place::Top, Place::Center, Place::Bottom], recipe.place);
    }
    next.finish = chance.one(&[Finish::Original, Finish::Original, Finish::Duotone, Finish::Mono], Finish::Original);
    for i in (1..next.covers.len()).rev() {
        next.covers.swap(i, chance.under(i + 1));
    }
    next.seed = chance.under(97) as u32;
    next
}

/// The recipe with those covers, in a layout they are enough for.
pub fn with_covers(mut recipe: Recipe, covers: Vec<String>) -> Recipe {
    if recipe.layout.least() > covers.len() {
        recipe.layout = if covers.is_empty() { Layout::Type } else { Layout::Fan };
    }
    recipe.covers = covers;
    recipe
}

/// The recipe with a picture the listener brought, ahead of the others so
/// that every layout shows it. One that was only its title is that picture.
pub fn with_picture(mut recipe: Recipe, picture: &str) -> Recipe {
    if !recipe.added.iter().any(|added| added == picture) { recipe.added.push(picture.into()); }
    recipe.covers.retain(|cover| cover != picture);
    recipe.covers.insert(0, picture.into());
    recipe.seed = 0;
    if recipe.layout == Layout::Type { recipe.layout = Layout::Full; }
    recipe
}

/// A cover made before, without the pictures that are gone since.
pub fn reopened(recipe: Recipe, covers: &[String]) -> Recipe {
    let left = recipe.covers.iter().filter(|cover| covers.contains(cover)).cloned().collect();
    with_covers(recipe, left)
}

/// The palettes offered, with the one in use among them.
pub fn offered(mut palettes: Vec<Palette>, used: &Palette) -> Vec<Palette> {
    if !palettes.contains(used) {
        palettes.pop();
        palettes.insert(0, used.clone());
    }
    palettes
}

/// Numbers out of one (splitmix64), so a test knows what comes.
struct Chance(u64);

impl Chance {
    fn under(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % most.max(1) as u64) as usize
    }

    fn one<T: Clone>(&mut self, from: &[T], or: T) -> T { from.get(self.under(from.len())).cloned().unwrap_or(or) }

    /// One that is not `now`, unless there is no other.
    fn other<T: Clone + PartialEq>(&mut self, from: &[T], now: &T) -> T {
        let others: Vec<T> = from.iter().filter(|one| *one != now).cloned().collect();
        self.one(&others, now.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_brought_is_seen_in_every_layout_and_once() {
        for layout in Layout::ALL {
            let mut recipe = Recipe::new(layout, covers(9), "Night", crate::fallback().remove(0));
            recipe.seed = 5;
            let made = with_picture(with_picture(recipe, "/mine.jpg"), "/mine.jpg");
            assert_eq!((made.covers.len(), made.added.as_slice()), (10, ["/mine.jpg".to_string()].as_slice()));
            assert!(crate::scene(&made).tiles.iter().any(|tile| tile.cover == "/mine.jpg"), "{layout:?}");
        }
    }

    fn covers(count: usize) -> Vec<String> { (0..count).map(|i| format!("/{i}.jpg")).collect() }

    #[test]
    fn it_opens_with_a_layout_its_covers_are_enough_for() {
        for (count, layout) in [(0, Layout::Type), (1, Layout::Full), (2, Layout::Records), (3, Layout::Lead), (20, Layout::Lead)] {
            let recipe = first("Night Drive", &covers(count), &crate::fallback());
            assert_eq!(recipe.layout, layout);
            assert_eq!(recipe.covers.len(), count.min(9));
            assert_eq!(recipe.title, "Night Drive");
        }
    }

    #[test]
    fn a_shuffle_keeps_the_title_and_the_pictures_and_changes_the_rest() {
        let palettes = crate::fallback();
        let mut recipe = first("Night Drive", &covers(6), &palettes);
        for random in 0..200 {
            let next = shuffled(&recipe, &palettes, random);
            assert_eq!(next.title, "Night Drive");
            assert_ne!(next.place, Place::Off);
            assert_ne!(next.layout, recipe.layout);
            assert_ne!(next.palette, recipe.palette);
            assert_ne!(next.font, recipe.font);
            let mut used = next.covers.clone();
            used.sort();
            assert_eq!(used, covers(6));
            recipe = next;
        }
        recipe.place = Place::Off;
        assert!((0..50).all(|random| shuffled(&recipe, &palettes, random).place == Place::Off), "a title taken away stays away");
        assert_eq!(shuffled(&first("", &[], &palettes), &palettes, 3).layout, Layout::Type);
    }

    #[test]
    fn a_cover_made_before_opens_with_the_pictures_that_are_left() {
        let recipe = first("Night Drive", &covers(3), &crate::fallback());
        assert_eq!(reopened(recipe.clone(), &covers(5)), recipe);
        let left = reopened(recipe.clone(), &["/2.jpg".to_string()]);
        assert_eq!((left.layout, left.covers), (Layout::Fan, vec!["/2.jpg".to_string()]));
        assert_eq!(reopened(recipe, &[]).layout, Layout::Type);
    }

    #[test]
    fn the_palette_in_use_is_always_offered() {
        let own = Palette::new("#101010", "#fafafa", "#ff0000");
        let offered = offered(crate::fallback(), &own);
        assert_eq!((offered.len(), &offered[0]), (7, &own));
        assert_eq!(super::offered(crate::fallback(), &crate::fallback()[3]), crate::fallback());
    }
}
