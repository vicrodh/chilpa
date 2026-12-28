//! The colors a set of covers lends to the one made of them.
use crate::recipe::Palette;
use image::RgbImage;

/// How many are offered.
const OFFERED: usize = 7;
/// What a title needs over its ground to be read.
const CONTRAST: f32 = 4.5;
/// The contrast letters as large as a title need.
const LARGE: f32 = 3.0;
/// Hues are counted in as many parts of the circle.
const HUES: usize = 24;
const SAMPLE: u32 = 32;

/// The ones offered when the covers have no color to lend.
pub fn fallback() -> Vec<Palette> {
    [("#2b1055", "#ffe3a8", "#ff7a59"), ("#f2e6cf", "#17324d", "#e4472b"), ("#111318", "#f7f3ea", "#f7d23e"), ("#123f33", "#f3eab9", "#9ccf9a"),
     ("#e9b8c4", "#2a1a2e", "#d8574a"), ("#f5b92f", "#4d1a10", "#fff4dc"), ("#1c0d30", "#ffd1ec", "#b985ea")]
        .map(|(bg, ink, hot)| Palette::new(bg, ink, hot)).to_vec()
}

/// Seven palettes made of the colors that weigh most in the covers, dark and
/// light, each with a title that can be read.
pub fn palettes(covers: &[RgbImage]) -> Vec<Palette> {
    let hues = heaviest(covers);
    let Some(&first) = hues.first() else { return fallback() };
    // One color alone is joined by its neighbors.
    let second = hues.get(1).copied().unwrap_or((first + 0.09) % 1.0);
    let third = hues.get(2).copied().unwrap_or((first + 0.91) % 1.0);
    [
        ((first, 0.60, 0.17), (second, 0.85, 0.86), (second, 0.85, 0.62)),
        ((first, 0.50, 0.90), (first, 0.55, 0.17), (second, 0.72, 0.50)),
        ((first, 0.14, 0.08), (first, 0.20, 0.95), (first, 0.85, 0.60)),
        ((second, 0.55, 0.18), (first, 0.60, 0.88), (third, 0.75, 0.62)),
        ((first, 0.62, 0.42), (first, 0.60, 0.95), (second, 0.80, 0.75)),
        ((second, 0.72, 0.64), (first, 0.60, 0.12), (second, 0.60, 0.95)),
        ((third, 0.45, 0.84), (third, 0.50, 0.15), (first, 0.70, 0.48)),
    ].map(|(bg, ink, hot): (Hsl, Hsl, Hsl)| {
        let ground = rgb(bg);
        Palette { bg: hex(ground), ink: hex(readable(ink, ground)), hot: hex(rgb(hot)) }
    }).to_vec()
}

const _: () = assert!(OFFERED == 7);

type Hsl = (f32, f32, f32);

/// Up to three hues, apart from each other, by how much of the covers they
/// take and how strong they are there. None in covers without color.
fn heaviest(covers: &[RgbImage]) -> Vec<f32> {
    // Each hue is added as a point on the circle, so its middle is a mean.
    let mut bins = [(0f32, 0f32, 0f32); HUES];
    let mut seen = 0f32;
    for cover in covers.iter().filter(|cover| cover.width() > 0 && cover.height() > 0) {
        let small = image::imageops::thumbnail(cover, SAMPLE, SAMPLE);
        for pixel in small.pixels() {
            let (h, s, l) = hsl(pixel.0);
            seen += 1.0;
            let weight = s * (1.0 - (l * 2.0 - 1.0).abs());
            if weight < 0.08 { continue; }
            let bin = &mut bins[((h * HUES as f32) as usize).min(HUES - 1)];
            let angle = h * std::f32::consts::TAU;
            *bin = (bin.0 + weight, bin.1 + weight * angle.cos(), bin.2 + weight * angle.sin());
        }
    }
    let mut order: Vec<usize> = (0..HUES).filter(|&i| bins[i].0 > seen * 0.005).collect();
    order.sort_by(|&a, &b| bins[b].0.total_cmp(&bins[a].0));
    let mut hues: Vec<f32> = Vec::new();
    for bin in order {
        let (_, x, y) = bins[bin];
        let hue = (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0);
        let apart = |other: &f32| { let gap = (hue - other).abs(); gap.min(1.0 - gap) > 0.08 };
        if hues.iter().all(apart) { hues.push(hue); }
        if hues.len() == 3 { break; }
    }
    hues
}

/// The color, lighter or darker until it reads over the ground.
fn readable((h, s, mut l): Hsl, ground: [u8; 3]) -> [u8; 3] {
    let step = if luminance(ground) < 0.18 { 0.02 } else { -0.02 };
    loop {
        let color = rgb((h, s, l));
        if contrast(color, ground) >= CONTRAST || !(0.0..=1.0).contains(&l) { return color; }
        l += step;
    }
}

fn luminance(color: [u8; 3]) -> f32 {
    let [r, g, b] = color.map(|part| {
        let part = f32::from(part) / 255.0;
        if part <= 0.03928 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn hsl(color: [u8; 3]) -> Hsl {
    let [r, g, b] = color.map(|part| f32::from(part) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (l, span) = ((most + least) / 2.0, most - least);
    if span < 1e-4 { return (0.0, 0.0, l); }
    let s = span / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4);
    let h = if most == r { (g - b) / span } else if most == g { (b - r) / span + 2.0 } else { (r - g) / span + 4.0 };
    ((h / 6.0).rem_euclid(1.0), s, l)
}

fn rgb((h, s, l): Hsl) -> [u8; 3] {
    let l = l.clamp(0.0, 1.0);
    let reach = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|offset| {
        let k = (offset + h * 12.0) % 12.0;
        ((l - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    })
}

fn hex([r, g, b]: [u8; 3]) -> String { format!("#{r:02x}{g:02x}{b:02x}") }

/// `#rrggbb` as its bytes; anything else is nothing.
pub(crate) fn bytes(color: &str) -> Option<[u8; 3]> {
    let digits = color.strip_prefix('#').filter(|digits| digits.len() == 6 && digits.is_ascii())?;
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// The color that stands out, taken towards the ground until a large title
/// can be read over it.
pub(crate) fn beneath(palette: &Palette) -> String {
    let (Some(hot), Some(bg), Some(ink)) = (bytes(&palette.hot), bytes(&palette.bg), bytes(&palette.ink)) else { return palette.hot.clone() };
    let mixed = |step: u8| {
        let part = f32::from(step) / 10.0;
        std::array::from_fn(|i| (f32::from(hot[i]) * (1.0 - part) + f32::from(bg[i]) * part).round() as u8)
    };
    hex((0..=10).map(mixed).find(|color| contrast(*color, ink) >= LARGE).unwrap_or(bg))
}

/// Halfway between the ground and `color`.
pub(crate) fn quieter(color: &str, palette: &Palette) -> String {
    let (Some(color), Some(bg)) = (bytes(color), bytes(&palette.bg)) else { return palette.bg.clone() };
    hex(std::array::from_fn(|i| (u16::from(color[i]) + u16::from(bg[i])).div_ceil(2) as u8))
}

/// How light a color is, to put them in order.
pub(crate) fn light(color: &str) -> f32 { bytes(color).map_or(0.0, luminance) }

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn plain(color: [u8; 3]) -> RgbImage { RgbImage::from_pixel(64, 64, Rgb(color)) }

    fn read(offered: &[Palette]) {
        assert_eq!(offered.len(), OFFERED);
        for (i, palette) in offered.iter().enumerate() {
            let (bg, ink) = (bytes(&palette.bg).unwrap(), bytes(&palette.ink).unwrap());
            assert!(contrast(bg, ink) >= CONTRAST, "{i}: {palette:?} {}", contrast(bg, ink));
            assert!(!offered[..i].contains(palette), "{i} twice: {palette:?}");
        }
    }

    #[test]
    fn every_palette_can_be_read_whatever_the_covers() {
        read(&fallback());
        for hue in 0..36 {
            read(&palettes(&[plain(rgb((hue as f32 / 36.0, 0.8, 0.5)))]));
        }
        read(&palettes(&[plain([200, 30, 30]), plain([20, 60, 200]), plain([240, 210, 40])]));
    }

    #[test]
    fn a_title_can_be_read_over_the_circle_of_every_palette() {
        for hue in 0..36 {
            let near = (hue as f32 / 36.0 + 0.1) % 1.0;
            for palette in palettes(&[plain(rgb((hue as f32 / 36.0, 0.8, 0.5))), plain(rgb((near, 0.9, 0.7)))]) {
                let circle = bytes(&beneath(&palette)).unwrap();
                assert!(contrast(circle, bytes(&palette.ink).unwrap()) >= LARGE, "{palette:?}");
            }
        }
        let clear = Palette { bg: "#000000".into(), ink: "#ffffff".into(), hot: "#c01020".into() };
        assert_eq!(beneath(&clear), clear.hot, "one that can be read already stays as it is");
    }

    #[test]
    fn the_colors_are_the_covers() {
        let offered = palettes(&[plain([200, 30, 30]), plain([200, 30, 30]), plain([30, 60, 200])]);
        let (red, _, _) = hsl(bytes(&offered[0].bg).unwrap());
        assert!(!(0.04..=0.96).contains(&red), "the heaviest one is the ground: {red}");
        let (blue, _, _) = hsl(bytes(&offered[0].hot).unwrap());
        assert!((0.58..0.72).contains(&blue), "the next one stands out: {blue}");
    }

    #[test]
    fn covers_without_color_get_the_ones_of_always() {
        assert_eq!(palettes(&[]), fallback());
        assert_eq!(palettes(&[plain([0, 0, 0]), plain([128, 128, 128]), plain([255, 255, 255])]), fallback());
        assert_eq!(palettes(&[RgbImage::new(0, 0)]), fallback());
    }
}
