//! Phantom's App icon, the ghost, drawn from its own picture (`design/icons/picks/phantom.svg`)
//! with a Tile color (#417). Original is the shipped icon, untouched. Following the theme, its tile,
//! ghost and eyes are the colors the half's style gives that half's icon ([`GhostColors`], #1484); a
//! style that gives none can't be followed. A tile color set by
//! hand tints it as mapping B of the #417 mockups has it: the tile a gradient of that color, 10%
//! lighter at the top and darker at the bottom (25% in a Light look, 45% in a Dark one); the ghost
//! the look's Surface in Light and its Text in Dark; the eyes the tile color darkened (55%, 60%). A half whose look isn't Phantom takes that ghost from a
//! fresh install's look for the half. Every tile is a gradient of its color, whoever gave it.

use super::super::icon::{GhostColors, IconSetting, IconValues, StyleIcon, Tint, ghost_colors};
use super::super::setting::Rgb;
use super::super::theme::Appearance;
use super::super::{Look, Style};

/// The tile's color setting.
pub const TILE: &str = "tile";

pub static ICONS: [StyleIcon; 1] = [StyleIcon {
    id: "phantom",
    settings: &[IconSetting { key: TILE, label: "Tile" }],
    follows: |look, half| ghost_colors(look, half).is_some(),
    draw,
    color,
}];

/// The picture the shipped icon is rendered from.
const PICTURE: &str = include_str!("../../../../design/icons/picks/phantom.svg");

/// What the picture's colors are, as it's written: the tile's gradient, the ghost and the eyes.
const TILE_TOP: &str = r##"<stop offset="0" stop-color="#2a2a2c"/>"##;
const TILE_BOTTOM: &str = r##"<stop offset="1" stop-color="#0a0a0a"/></linearGradient>"##;
const GHOST: &str = r##"fill="#ededed" stroke="#ededed""##;
const EYE: &str = r##"fill="#0a0a0a"/>"##;

/// The tile's own color, as its swatch shows it while the icon is Original: the top of its gradient.
const ORIGINAL: Rgb = Rgb::Srgb([0x2a, 0x2a, 0x2c]);

/// The tile color `values` give in `half`: `None` for the icon's own.
fn tile(values: &IconValues, look: &Look, half: Appearance) -> Option<Rgb> {
    match values.get(TILE).copied().unwrap_or_default() {
        Tint::Original => None,
        Tint::Follow => ghost_colors(look, half).map(|colors| colors.tile),
        Tint::Color(rgb) => Some(rgb),
    }
}

fn color(key: &str, values: &IconValues, look: &Look, half: Appearance) -> Rgb {
    debug_assert_eq!(key, TILE);
    tile(values, look, half).unwrap_or(ORIGINAL)
}

/// The colors of a `tile` set by hand in `half`, and whether its look is dark.
fn by_hand(tile: Rgb, look: &Look, half: Appearance) -> (GhostColors, bool) {
    let fresh;
    let look = if look.style == super::PHANTOM.id() {
        look
    } else {
        fresh = Look::build(&super::theme_half(half == Appearance::Dark));
        &fresh
    };
    let dark = look.ui.tokens().dark;
    let ghost = look.resolved.color(if dark { "text" } else { "surface" }).unwrap_or(Rgb::Srgb([0xed, 0xed, 0xed]));
    (GhostColors { tile, ghost, eyes: mix(tile, Rgb::Srgb([0; 3]), if dark { 0.60 } else { 0.55 }) }, dark)
}

fn draw(values: &IconValues, look: &Look, half: Appearance) -> Option<String> {
    let (GhostColors { tile, ghost, eyes }, dark) = match values.get(TILE).copied().unwrap_or_default() {
        Tint::Original => return None,
        Tint::Follow => (ghost_colors(look, half)?, look.ui.tokens().dark),
        Tint::Color(tile) => by_hand(tile, look, half),
    };
    let top = mix(tile, Rgb::Srgb([0xff; 3]), 0.10);
    let bottom = mix(tile, Rgb::Srgb([0; 3]), if dark { 0.45 } else { 0.25 });
    Some(
        PICTURE
            .replacen(TILE_TOP, &format!(r#"<stop offset="0" stop-color="{}"/>"#, svg_color(top)), 1)
            .replacen(TILE_BOTTOM, &format!(r#"<stop offset="1" stop-color="{}"/></linearGradient>"#, svg_color(bottom)), 1)
            .replacen(GHOST, &format!(r#"fill="{0}" stroke="{0}""#, svg_color(ghost)), 1)
            .replace(EYE, &format!(r#"fill="{}"/>"#, svg_color(eyes))),
    )
}

/// A color as the drawing writes it: `#rrggbb` for one in sRGB, CSS's `color(display-p3 r g b)`
/// for one past it, which the drawing keeps ([`wide`](crate::platform::app_icon::wide::wide)).
fn svg_color(rgb: Rgb) -> String {
    match rgb {
        Rgb::Srgb(_) => rgb.hex(),
        Rgb::DisplayP3(bytes) => {
            let [r, g, b] = bytes.map(|c| format!("{:.4}", f64::from(c) / 255.0).trim_end_matches('0').trim_end_matches('.').to_owned());
            format!("color(display-p3 {r} {g} {b})")
        }
    }
}

/// `a` moved `t` of the way to `b`, byte by byte, as the mockups mixed them: in sRGB's bytes for
/// two sRGB colors, in Display P3's when either is P3 (the mix of two colors only sRGB holds is
/// sRGB's, as ever).
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let towards = |a: [u8; 3], b: [u8; 3]| -> [u8; 3] {
        std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8)
    };
    match (a, b) {
        (Rgb::Srgb(a), Rgb::Srgb(b)) => Rgb::Srgb(towards(a, b)),
        (a, b) => Rgb::p3(towards(a.p3_bytes(), b.p3_bytes())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::ThemeHalf;

    fn values(tint: Tint) -> IconValues {
        [(TILE.to_owned(), tint)].into()
    }

    /// Every color the tint changes is where the picture says: one tile top and bottom, one ghost,
    /// two eyes (and the tile's 1-px hem, `#0a0a0a` too, is no eye).
    #[test]
    fn the_picture_has_each_color_the_tint_changes() {
        assert_eq!(PICTURE.matches(TILE_TOP).count(), 1);
        assert_eq!(PICTURE.matches(TILE_BOTTOM).count(), 1);
        assert_eq!(PICTURE.matches(GHOST).count(), 1);
        assert_eq!(PICTURE.matches(EYE).count(), 2);
    }

    /// A tile past sRGB is drawn keeping P3: its gradient's stops and the eyes mixed from it are
    /// `color(display-p3 …)`, each in P3's bytes; one sRGB holds is drawn as ever.
    #[test]
    fn a_p3_tile_is_drawn_keeping_p3() {
        let look = super::super::look(false);
        let green = Rgb::DisplayP3([0, 255, 0]);
        let svg = draw(&values(Tint::Color(green)), &look, Appearance::Light).expect("drawn");
        assert!(svg.contains(r#"<stop offset="0" stop-color="color(display-p3 "#), "the top stop: {svg}");
        assert!(svg.contains(r#"<stop offset="1" stop-color="color(display-p3 "#), "the bottom stop");
        let blue = draw(&values(Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0]))), &look, Appearance::Light).expect("drawn");
        assert!(!blue.contains("display-p3"), "an sRGB tile is as it was");
        assert_eq!(mix(Rgb::Srgb([0, 0, 0]), Rgb::Srgb([255; 3]), 0.5), Rgb::Srgb([128; 3]), "two sRGB colors mix in sRGB");
        assert_eq!(mix(green, Rgb::Srgb([0; 3]), 0.0), green, "a P3 end stays P3");
        assert!(matches!(mix(green, Rgb::Srgb([0; 3]), 0.5), Rgb::DisplayP3(_)), "half-way to black is still past sRGB");
    }

    /// The Phantom icon with a P3 orange tile, as the Dock gets it: a PNG tagged Display P3 with the
    /// orange's P3 bytes in its tile (`PHANTOM_DUMP_P3_PNG=<dir>` writes it for a look, to open on
    /// a P3 screen).
    #[cfg(target_os = "macos")]
    #[test]
    fn the_docks_png_of_a_p3_tile_is_tagged_display_p3() {
        let look = super::super::look(false);
        let svg = draw(&values(Tint::Color(Rgb::DisplayP3([0xff, 0x66, 0x0d]))), &look, Appearance::Light).expect("drawn");
        let png = crate::platform::app_icon::appkit::drawn_png(&svg, &rune::ImageCache::new(std::sync::Arc::new(|| {}))).expect("drawn");
        if let Some(dir) = std::env::var_os("PHANTOM_DUMP_P3_PNG") {
            std::fs::write(std::path::Path::new(&dir).join("dock-p3-tile.png"), &png).unwrap();
        }
        // The PNG's chunks, by type.
        let mut chunks = Vec::new();
        let mut at = 8;
        while at + 8 <= png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            chunks.push(String::from_utf8_lossy(&png[at + 4..at + 8]).into_owned());
            at += 12 + len;
        }
        assert!(chunks.iter().any(|c| c == "iCCP" || c == "cICP"), "tagged: {chunks:?}");
    }

    #[test]
    fn original_is_the_shipped_picture_and_its_swatch_the_tiles_own() {
        let look = super::super::look(false);
        assert_eq!(draw(&IconValues::new(), &look, Appearance::Light), None);
        assert_eq!(draw(&values(Tint::Original), &look, Appearance::Dark), None);
        assert_eq!(color(TILE, &IconValues::new(), &look, Appearance::Light), ORIGINAL);
    }

    /// Following the look, the tile is its Background, the ghost its Text and the eyes the tile's
    /// color, in both Tones (the Accent never shows); in a look whose style gives none, it's the icon's own.
    #[test]
    fn follow_theme_is_its_background_tile_text_ghost_and_tile_colored_eyes() {
        for dark in [false, true] {
            let look = super::super::look(dark);
            let tile = look.resolved.color("background").unwrap();
            let ghost = look.resolved.color("text").unwrap();
            assert_ne!(tile, look.resolved.color("accent").unwrap(), "not the accent");
            let half = if dark { Appearance::Dark } else { Appearance::Light };
            let svg = draw(&values(Tint::Follow), &look, half).expect("drawn");
            assert!(svg.contains(&format!(r#"stop-color="{}""#, mix(tile, Rgb::Srgb([0xff; 3]), 0.1).hex())), "the tile's top");
            assert!(svg.contains(&format!(r#"fill="{0}" stroke="{0}""#, ghost.hex())), "the ghost");
            assert_eq!(svg.matches(&format!(r#"fill="{}"/>"#, tile.hex())).count(), 2, "both eyes are the tile's color");
            assert_eq!(color(TILE, &values(Tint::Follow), &look, half), tile);
            let none = Look::build(&ThemeHalf::defaults(&crate::style::tests::SAMPLE));
            assert_eq!(draw(&values(Tint::Follow), &none, half), None, "nothing to follow");
        }
    }

    /// A color set by hand draws on any half, and the drawing is an SVG resvg (Rune's) renders.
    #[test]
    fn a_hand_set_tile_draws_and_renders() {
        let blue = Rgb::Srgb([0x3f, 0x7e, 0xd0]);
        let svg = draw(&values(Tint::Color(blue)), &Look::build(&ThemeHalf::defaults(&crate::style::tests::SAMPLE)), Appearance::Dark)
            .expect("drawn");
        assert!(svg.contains(&format!(r#"stop-color="{}""#, mix(blue, Rgb::Srgb([0; 3]), 0.45).hex())), "Dark's bottom");
        assert_eq!(svg.matches(&format!(r#"fill="{}"/>"#, mix(blue, Rgb::Srgb([0; 3]), 0.6).hex())).count(), 2, "both eyes");
        let (w, h, rgba) = rune::image::svg_rgba(svg.as_bytes(), 64).expect("renders");
        assert_eq!((w, h), (64, 64));
        // The tile's middle is blue-ish.
        let at = ((32 * 64 + 12) * 4) as usize;
        assert!(rgba[at + 2] > rgba[at], "blue over red at the tile's edge: {:?}", &rgba[at..at + 4]);
    }
}
