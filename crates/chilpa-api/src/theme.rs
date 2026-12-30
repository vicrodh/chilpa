//! Which theme is on, and the rows Settings draws for it.
//!
//! What a theme is and how its tokens are worked out belongs to
//! `chilpa-theme` (its `tokens` module); the names are re-exported here for
//! the window.

pub mod choice;
mod settings;
pub mod shelf;

pub use chilpa_theme::tokens::{for_choice, parse_color, Rgba, Shadow, Theme, BUILT_IN, TOKENS};
pub use chilpa_theme::{
    apca_lc, base_from_theme, contrast_ratio, relative_luminance, theme_from_base, CustomThemeBase,
    ThemeColors,
};
