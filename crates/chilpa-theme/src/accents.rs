//! The accents Settings offers over a theme's own: four fixed colours and
//! the families that change shade with the theme, deep on a light one and
//! bright on a dark one. Any other `#rrggbb` is the user's own colour.

/// One accent of the list. `value` is what is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accent {
    pub value: &'static str,
    pub on_light: &'static str,
    pub on_dark: &'static str,
}

const fn fixed(hex: &'static str) -> Accent {
    Accent { value: hex, on_light: hex, on_dark: hex }
}

/// In the order of the swatches, after the theme's own.
pub const ACCENTS: [Accent; 7] = [
    fixed("#A3161F"),
    fixed("#D8323A"),
    Accent { value: "amber", on_light: "#B45309", on_dark: "#F0A13A" },
    Accent { value: "green", on_light: "#2F7D4F", on_dark: "#4FB477" },
    fixed("#3DAEE9"),
    Accent { value: "violet", on_light: "#6F42C1", on_dark: "#A78BFA" },
    fixed("#5C6166"),
];

/// The value that stands for a colour of the user's own in the list.
pub const OWN: &str = "own";

/// The colour a kept choice draws on a theme: its shade, or itself.
pub fn shade(choice: &str, dark: bool) -> &str {
    match ACCENTS.iter().find(|a| a.value == choice) {
        Some(accent) if dark => accent.on_dark,
        Some(accent) => accent.on_light,
        None => choice,
    }
}

/// The list as (values, colours): the theme's own first and the user's own
/// last. A family with two shades says both, `light/dark`, and the window
/// draws the one for the theme in use.
pub fn list() -> (Vec<String>, Vec<String>) {
    let mut out = (vec![String::new()], vec![String::new()]);
    for accent in ACCENTS {
        out.0.push(accent.value.to_string());
        out.1.push(if accent.on_light == accent.on_dark { accent.value.to_string() } else { format!("{}/{}", accent.on_light, accent.on_dark) });
    }
    out.0.push(OWN.to_string());
    out.1.push(OWN.to_string());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{contrast_ratio, palette, Rgba, ALL};

    #[test]
    fn a_family_takes_the_shade_of_the_theme_and_a_color_stays_itself() {
        assert_eq!(shade("green", false), "#2F7D4F");
        assert_eq!(shade("green", true), "#4FB477");
        assert_eq!(shade("#A3161F", true), "#A3161F");
        assert_eq!(shade("#123456", false), "#123456");
        assert_eq!(shade("", true), "");
    }

    #[test]
    fn the_families_can_be_read_on_every_theme_of_the_registry() {
        for id in ALL {
            let window = palette(*id).surface_main;
            let dark = crate::relative_luminance(window) < 0.5;
            for accent in ACCENTS.iter().filter(|a| a.on_light != a.on_dark) {
                let color = Rgba::from_hex(shade(accent.value, dark)).unwrap();
                let ratio = contrast_ratio(color, window);
                assert!(ratio >= 3.0, "{} on {}: {ratio:.2}", accent.value, id.slug());
            }
        }
    }

    #[test]
    fn the_list_starts_with_the_themes_own_and_ends_with_the_users() {
        let (values, colors) = list();
        assert_eq!(values.len(), colors.len());
        assert_eq!((values[0].as_str(), values.last().unwrap().as_str()), ("", OWN));
        assert_eq!(colors[values.iter().position(|v| v == "violet").unwrap()], "#6F42C1/#A78BFA");
    }
}
