//! Covers made out of other covers: what one is made of (`Recipe`), where
//! each piece goes (`scene`), the colors its covers lend (`palettes`) and
//! the choices made for the listener (`first`, `shuffled`).
//!
//! It knows titles and pictures. Whose cover it is, a playlist's or a
//! record's, is its caller's; so is drawing it: every measure of a scene is
//! a part of the side, and the same scene draws the preview and the file.
mod choose;
mod colors;
mod design;
mod recipe;
mod scene;
mod title;

pub use choose::{first, offered, reopened, shuffled, with_covers, with_picture};
pub use colors::{fallback, palettes};
pub use design::Mark;
pub use recipe::{Design, Finish, Font, Layout, Palette, Place, Recipe};
pub use scene::{scene, Scene, Shape, Tile};
pub use title::{Fill, Title};
