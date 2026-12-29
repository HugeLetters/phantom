//! Phantom's App icon, the ghost, drawn from its own picture (`design/icons/picks/phantom.svg`)
//! with a Tile color (#417). Original is the shipped icon, untouched. Following the theme, its tile,
//! ghost and eyes are the colors the half's style gives ([`Colors`], #1484). A tile color set by
//! hand tints it as mapping B of the #417 mockups has it: the tile a gradient of that color, 10%
//! lighter at the top and darker at the bottom (25% in a Light look, 45% in a Dark one); the eyes the tile color
//! darkened (55%, 60%); the ghost what the style says for such a tile, else a fresh install's: its Surface in Light and its
//! Text in Dark. Every tile is a gradient of its color, whoever gave it.

use super::Tint;
use super::family::{Choice, Chosen, IconFamily, IconSetting, svg_color};
use crate::style::setting::Rgb;
use crate::style::theme::Appearance;

/// What a style may give it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub tile: Rgb,
    pub ghost: Rgb,
    pub eyes: Rgb,
    /// The ghost on a tile a person colored by hand; `None` leaves that icon as the family draws it for no style.
    pub ghost_by_hand: Option<Rgb>,
}

pub const TILE: IconSetting<Colors> =
    IconSetting { key: "tile", label: "Tile", default: Tint::Original, original: ORIGINAL, follows: |colors| colors.tile };

pub static GHOST: IconFamily<Colors> = IconFamily { id: "phantom", icons: &["phantom"], settings: &[TILE], draw };

/// What the picture's colors are, as it's written: the tile's gradient, the ghost and the eyes.
const TILE_TOP: &str = r##"<stop offset="0" stop-color="#2a2a2c"/>"##;
const TILE_BOTTOM: &str = r##"<stop offset="1" stop-color="#0a0a0a"/></linearGradient>"##;
const GHOST_FILL: &str = r##"fill="#ededed" stroke="#ededed""##;
const EYE: &str = r##"fill="#0a0a0a"/>"##;

/// The tile's own color: the top of its gradient.
const ORIGINAL: Rgb = Rgb::Srgb([0x2a, 0x2a, 0x2c]);

/// The ghost on a tile set by hand where the style says nothing: a fresh install's Surface in Light, its Text in Dark.
const ON_LIGHT: Rgb = Rgb::Srgb([0xff, 0xff, 0xff]);
const ON_DARK: Rgb = Rgb::Srgb([0xef, 0xf0, 0xf2]);

/// The colors of a `tile` set by hand, and whether it darkens as a dark look's tile does.
fn by_hand(tile: Rgb, chosen: &Chosen<Colors>) -> (Colors, bool) {
    let said = chosen.style.and_then(|colors| colors.ghost_by_hand);
    let (ghost, dark) = match (said, chosen.half) {
        (Some(ghost), _) => (ghost, chosen.dark),
        (None, Appearance::Light) => (ON_LIGHT, false),
        (None, Appearance::Dark) => (ON_DARK, true),
    };
    let eyes = mix(tile, Rgb::Srgb([0; 3]), if dark { 0.60 } else { 0.55 });
    (Colors { tile, ghost, eyes, ghost_by_hand: said }, dark)
}

fn draw(picture: &str, chosen: &Chosen<Colors>) -> Option<String> {
    let (Colors { tile, ghost, eyes, .. }, dark) = match chosen.of(&TILE) {
        Choice::Original => return None,
        Choice::Follow(colors) => (*colors, chosen.dark),
        Choice::ByHand(tile) => by_hand(tile, chosen),
    };
    let top = mix(tile, Rgb::Srgb([0xff; 3]), 0.10);
    let bottom = mix(tile, Rgb::Srgb([0; 3]), if dark { 0.45 } else { 0.25 });
    Some(
        picture
            .replacen(TILE_TOP, &format!(r#"<stop offset="0" stop-color="{}"/>"#, svg_color(top)), 1)
            .replacen(TILE_BOTTOM, &format!(r#"<stop offset="1" stop-color="{}"/></linearGradient>"#, svg_color(bottom)), 1)
            .replacen(GHOST_FILL, &format!(r#"fill="{0}" stroke="{0}""#, svg_color(ghost)), 1)
            .replace(EYE, &format!(r#"fill="{}"/>"#, svg_color(eyes))),
    )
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
    use crate::style::icon::{AnyFamily, IconValues, square};
    use crate::style::{Look, ThemeHalf};

    fn values(tint: Tint) -> IconValues {
        [(TILE.key.to_owned(), tint)].into()
    }

    fn drawn(values: &IconValues, look: &Look, half: Appearance) -> Option<String> {
        GHOST.draw("phantom", values, look, half)
    }

    fn swatch(values: &IconValues, look: &Look, half: Appearance) -> Rgb {
        GHOST.color(TILE.key, values, look, half).expect("its setting")
    }

    /// What a tile set by hand has on it where the style says nothing is a fresh install's.
    #[test]
    fn a_style_that_says_nothing_has_a_fresh_installs_ghost_by_hand() {
        let [light, dark] = [false, true].map(|dark| Look::phantom(dark).resolved);
        assert_eq!([light.color("surface"), dark.color("text")], [Some(ON_LIGHT), Some(ON_DARK)]);
    }

    /// Every color the tint changes is where the picture says: one tile top and bottom, one ghost,
    /// two eyes (and the tile's 1-px hem, `#0a0a0a` too, is no eye).
    #[test]
    fn the_picture_has_each_color_the_tint_changes() {
        let picture = square::picture("phantom").expect("it ships");
        assert_eq!(picture.matches(TILE_TOP).count(), 1);
        assert_eq!(picture.matches(TILE_BOTTOM).count(), 1);
        assert_eq!(picture.matches(GHOST_FILL).count(), 1);
        assert_eq!(picture.matches(EYE).count(), 2);
    }

    /// A tile past sRGB is drawn keeping P3: its gradient's stops and the eyes mixed from it are
    /// `color(display-p3 …)`, each in P3's bytes; one sRGB holds is drawn as ever.
    #[test]
    fn a_p3_tile_is_drawn_keeping_p3() {
        let look = Look::phantom(false);
        let green = Rgb::DisplayP3([0, 255, 0]);
        let svg = drawn(&values(Tint::Color(green)), &look, Appearance::Light).expect("drawn");
        assert!(svg.contains(r#"<stop offset="0" stop-color="color(display-p3 "#), "the top stop: {svg}");
        assert!(svg.contains(r#"<stop offset="1" stop-color="color(display-p3 "#), "the bottom stop");
        let blue = drawn(&values(Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0]))), &look, Appearance::Light).expect("drawn");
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
        let look = Look::phantom(false);
        let svg = drawn(&values(Tint::Color(Rgb::DisplayP3([0xff, 0x66, 0x0d]))), &look, Appearance::Light).expect("drawn");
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
        let look = Look::phantom(false);
        assert_eq!(drawn(&IconValues::new(), &look, Appearance::Light), None);
        assert_eq!(drawn(&values(Tint::Original), &look, Appearance::Dark), None);
        assert_eq!(swatch(&IconValues::new(), &look, Appearance::Light), ORIGINAL);
    }

    /// Following the look, the tile is its Background, the ghost its Text and the eyes the tile's
    /// color, in both Tones (the Accent never shows); in a look whose style gives none, it's the icon's own.
    #[test]
    fn follow_theme_is_its_background_tile_text_ghost_and_tile_colored_eyes() {
        for dark in [false, true] {
            let look = Look::phantom(dark);
            let tile = look.resolved.color("background").unwrap();
            let ghost = look.resolved.color("text").unwrap();
            assert_ne!(tile, look.resolved.color("accent").unwrap(), "not the accent");
            let half = if dark { Appearance::Dark } else { Appearance::Light };
            let svg = drawn(&values(Tint::Follow), &look, half).expect("drawn");
            assert!(svg.contains(&format!(r#"stop-color="{}""#, mix(tile, Rgb::Srgb([0xff; 3]), 0.1).hex())), "the tile's top");
            assert!(svg.contains(&format!(r#"fill="{0}" stroke="{0}""#, ghost.hex())), "the ghost");
            assert_eq!(svg.matches(&format!(r#"fill="{}"/>"#, tile.hex())).count(), 2, "both eyes are the tile's color");
            assert_eq!(swatch(&values(Tint::Follow), &look, half), tile);
            let none = Look::build(&ThemeHalf::defaults(&crate::style::tests::SAMPLE));
            assert_eq!(drawn(&values(Tint::Follow), &none, half), None, "nothing to follow");
        }
    }

    /// A color set by hand draws on any half, and the drawing is an SVG resvg (Rune's) renders.
    #[test]
    fn a_hand_set_tile_draws_and_renders() {
        let blue = Rgb::Srgb([0x3f, 0x7e, 0xd0]);
        let svg = drawn(&values(Tint::Color(blue)), &Look::build(&ThemeHalf::defaults(&crate::style::tests::SAMPLE)), Appearance::Dark)
            .expect("drawn");
        assert!(svg.contains(&format!(r#"stop-color="{}""#, mix(blue, Rgb::Srgb([0; 3]), 0.45).hex())), "Dark's bottom");
        assert_eq!(svg.matches(&format!(r#"fill="{}"/>"#, mix(blue, Rgb::Srgb([0; 3]), 0.6).hex())).count(), 2, "both eyes");
        let (w, h, rgba) = rune::image::svg_rgba(svg.as_bytes(), 64).expect("renders");
        assert_eq!((w, h), (64, 64));
        // The tile's middle is blue-ish.
        let at = ((32 * 64 + 12) * 4) as usize;
        assert!(rgba[at + 2] > rgba[at], "blue over red at the tile's edge: {:?}", &rgba[at..at + 4]);
    }

    /// The ghost is drawn as it was before a style registered its colors (#1701), in every style and half and however its
    /// tile is set: each drawing's hash, taken from the code before.
    #[test]
    fn every_ghost_is_drawn_as_before_registration() {
        const LIGHT: [u64; 2] = [0x1f21_2f68_b207_fd0c, 0xdd29_3c9d_7dee_1a29];
        const DARK: [u64; 2] = [0xed0c_9c6f_bdf4_8646, 0x36b1_22a0_fc5b_acca];
        let phantom = |dark, followed| (Look::phantom(dark), [Some(followed); 2], [if dark { DARK } else { LIGHT }; 2]);
        let [sample, thieves] = [&crate::style::tests::SAMPLE as &'static dyn crate::style::AppStyle, &crate::style::thieves::THIEVES]
            .map(|style| Look::build(&ThemeHalf::defaults(style)));
        for (look, followed, by_hand) in [
            phantom(false, 0x2571_2af3_1fae_ad62),
            phantom(true, 0x60b5_ecf0_3744_4cfb),
            (sample, [None; 2], [LIGHT, DARK]),
            (thieves, [Some(0x5794_0ea3_e6dc_7b58), Some(0xee62_d3eb_02fb_d596)], [LIGHT, DARK]),
        ] {
            for (i, half) in Appearance::BOTH.into_iter().enumerate() {
                let hash = |tint| drawn(&values(tint), &look, half).map(|svg| proto::fnv1a(svg.as_bytes()));
                assert_eq!(hash(Tint::Original), None);
                assert_eq!(hash(Tint::Follow), followed[i], "following, in {half:?}");
                let colors = [Rgb::Srgb([0x3f, 0x7e, 0xd0]), Rgb::DisplayP3([0xff, 0x66, 0x0d])];
                assert_eq!(colors.map(|rgb| hash(Tint::Color(rgb))), by_hand[i].map(Some), "by hand, in {half:?}");
            }
        }
    }
}
