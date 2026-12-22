//! The accents offered in Settings over the themes: the shade each takes and
//! the text written on it.
use chilpa_api::theme::{choice::resolve, parse_color};

#[test]
fn a_pale_accent_over_a_file_theme_takes_dark_text() {
    let on = |accent: &str| resolve("dark", true, Some(accent)).color("text.onAccent").unwrap().r;
    assert_eq!(on("#F0E68C"), 0.0);
    assert_eq!(on("#3DAEE9"), 1.0, "Breeze's own blue keeps its white");
    assert_eq!(on("#A3161F"), 1.0);
}

#[test]
fn a_family_follows_the_theme_from_light_to_dark() {
    let accent = |theme: &str| resolve(theme, false, Some("green")).color("accent");
    assert_eq!(accent("light"), parse_color("#2F7D4F"));
    assert_eq!(accent("dark"), parse_color("#4FB477"));
}
