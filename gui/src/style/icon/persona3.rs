//! Persona 3's App icons ([design/icons](../../../../design/icons/README.md#picks)): every blue or green of a drawing (the sky,
//! the water, the moon, the light on it, the figure's sheen and its shaded side) is a shade of one *Primary color*, worked out as
//! Persona 3's windows work out theirs ([`rule`](crate::style::reload::rule)): it takes the picked hue and keeps its own light. So
//! the moon stands out from the sky, and the figure from both, whatever is picked. Black, white, the figure's dark and its mask
//! stay. With nothing picked in the style that has an icon's own color each is the shipped picture.

use super::{Chosen, ColorSetting, Icon, Tint, svg_color};
use crate::style::oklab::lerp_oklab;
use crate::style::reload::rule::{Hex, Picks, lch};
use crate::style::setting::Rgb;

/// What a style may give an icon drawn in Persona 3's blues or greens.
pub struct Colors {
    pub primary: Rgb,
}

const fn primary(original: Rgb) -> ColorSetting<Colors> {
    ColorSetting { key: "primary", label: "Primary color", starts_as: Tint::Follow, original, from_style: |colors| colors.primary }
}

/// What the blue drawings are shades of, and the green ones: the two styles' own primary colors.
pub const BLUE: ColorSetting<Colors> = primary(Rgb::Srgb([0x5a, 0x7a, 0xf6]));
pub const GREEN: ColorSetting<Colors> = primary(Rgb::Srgb([0x30, 0x9c, 0x5c]));

/// The moon in a blue night.
const fn moonlit(id: &'static str) -> Icon<Colors> {
    Icon { id, settings: &[BLUE], draw: |picture, chosen| draw(picture, chosen, &BLUE, false) }
}

/// A bright blue ground.
const fn daylit(id: &'static str) -> Icon<Colors> {
    Icon { id, settings: &[BLUE], draw: |picture, chosen| draw(picture, chosen, &BLUE, true) }
}

/// The Dark Hour's greens.
const fn green(id: &'static str) -> Icon<Colors> {
    Icon { id, settings: &[GREEN], draw: |picture, chosen| draw(picture, chosen, &GREEN, false) }
}

pub static ICONS: [Icon<Colors>; 6] = [
    green("dark-hour"),
    moonlit("full-moon"),
    green("memento-mori-dark-hour"),
    daylit("memento-mori"),
    green("sea-of-souls-dark-hour"),
    daylit("sea-of-souls"),
];

/// The figure's shaded side, in the blue drawings and in the green.
const SIDES: [Hex; 2] = [0x16205a, 0x14301c];

/// Every color of the drawings that's a shade of the primary one.
const SHADES: [&[Hex]; 7] = [
    // The figure's shaded side, and the sheen at its edge.
    &SIDES,
    &[0x7fb2ff, 0xb9e85a],
    // Full Moon's sky, its moon, and the moon's seas.
    &[0x2d64e0, 0x0a1666, 0xf4f9ff, 0xcfe0ff, 0x9dbbf0, 0xa9c2ee],
    // Memento Mori's sky, and the shards.
    &[0x14a5ec, 0x7ff3ff, 0x2fd6ff],
    // Sea of Souls' water, and the light on it.
    &[0x36d8ff, 0x138fea, 0x1a1fb8, 0xc4fcff],
    // The Dark Hour's sky, its moon (the wedge, the shards and the light on its water too), and the moon's seas.
    &[0x2c4a1c, 0x081208, 0xf4ff9a, 0xc6e65a, 0x8fbf3a, 0x9dc24a, 0xe8ffd0],
    // Its water.
    &[0x4f7a22, 0x1f3d14, 0x050c05],
];

fn draw(picture: &str, chosen: &Chosen<Colors>, setting: &ColorSetting<Colors>, daylit: bool) -> String {
    recolored(picture, setting.original, chosen.color(setting), daylit)
}

fn hex(rgb: Rgb) -> Hex {
    rgb.srgb().into_iter().fold(0, |hex, byte| hex << 8 | u32::from(byte))
}

/// `picture`, a drawing in shades of `own`, in those of `primary`; the same text where the two are one. In one pass, so a shade
/// that comes to another of the [`SHADES`] isn't taken for it.
fn recolored(picture: &str, own: Rgb, primary: Rgb, daylit: bool) -> String {
    const VALUE: &str = "=\"";
    if primary == own {
        return picture.to_owned();
    }
    let primary = hex(primary);
    // By day, as nothing here is an error, whose red a pale red would be taken for.
    let picks = Picks::new([hex(own); 2], true, Some(primary), Some(primary));
    let yellow = if daylit { yellow(primary) } else { 0.0 };
    let shades = SHADES
        .concat()
        .into_iter()
        .map(|was| {
            let mut is = rune::Color::srgb(picks.main(was));
            if yellow > 0.0 && !SIDES.contains(&was) {
                is = lerp_oklab(is, rune::Color::srgb(picks.vivid(picks.main(was))), yellow);
            }
            (format!("#{was:06x}\""), svg_color(Rgb::of(is)))
        })
        .collect::<Vec<_>>();
    let mut parts = picture.split(VALUE);
    let mut out = String::with_capacity(picture.len() + 512);
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        out.push_str(VALUE);
        match shades.iter().find_map(|(was, is)| Some((is, part.strip_prefix(was.as_str())?))) {
            Some((is, rest)) => out.extend([is.as_str(), "\"", rest]),
            None => out.push_str(part),
        }
    }
    out
}

/// How yellow a color is, 0 to 1. Yellow no lighter than blue is mustard, so a bright ground is lighter in it.
fn yellow(primary: Hex) -> f32 {
    let [_, chroma, hue] = lch(primary);
    ((1.0 - (hue - 95.0).abs() / 35.0).max(0.0) * (chroma / 0.1).min(1.0)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::icon::{AnyIcon, IconValues, square};
    use crate::style::oklab::contrast;
    use crate::style::reload::{BOTH, DARK_HOUR, FULL_MOON, PRIMARY};
    use crate::style::setting::Value;
    use crate::style::theme::Appearance;
    use crate::style::{Look, ThemeHalf, thieves::THIEVES};

    /// What stays: black, white, no color, the figure's dark, and the mask with its face.
    const STAY: [&str; 9] = ["#000", "#05071a", "#040806", "#86e6ec", "#3fa9bd", "#d4fbff", "#06122e", "#ffffff", "#fff"];

    fn picture(icon: &Icon<Colors>) -> &'static str {
        square::picture(icon.id).expect("it ships")
    }

    /// `icon` in shades of `primary`.
    fn by_hand(icon: &Icon<Colors>, primary: Rgb) -> String {
        let values: IconValues = [("primary".to_owned(), Tint::Color(primary))].into();
        icon.draw(&values, &Look::phantom(false), Appearance::Light).unwrap_or_else(|| picture(icon).to_owned())
    }

    /// Every color written in a drawing, in its order.
    fn colors(svg: &str) -> Vec<&str> {
        svg.split("=\"").skip(1).filter_map(|part| part.split('"').next()).filter(|value| value.starts_with('#')).collect()
    }

    fn rgb(hex: Hex) -> Rgb {
        Rgb::Srgb([16, 8, 0].map(|by| (hex >> by) as u8))
    }

    /// The colors to try: every hue, vivid, pale, dark and weak, and those without one.
    fn picks() -> Vec<Rgb> {
        let hues = (0..360).step_by(15).flat_map(|hue| {
            [(0.62, 0.2), (0.9, 0.08), (0.3, 0.08), (0.6, 0.04)].map(|(l, c)| Rgb::of(rune::oklch(l, c, hue as f32).map_gamut_p3()))
        });
        hues.chain([0xe01e2c, 0xffd000, 0x9a4dff, 0x808080, 0x101018, 0xf4f4f4, 0x000000, 0xffffff].map(rgb)).collect()
    }

    /// Each color of each drawing is a shade of the primary color or one that stays, and the list has none that no drawing has.
    #[test]
    fn every_color_of_every_icon_follows_or_stays() {
        let mut met = std::collections::BTreeSet::new();
        for icon in &ICONS {
            let purple = by_hand(icon, rgb(0x9a4dff));
            let (was, is) = (colors(picture(icon)), colors(&purple));
            assert_eq!(was.len(), is.len(), "{}", icon.id);
            for (was, is) in was.into_iter().zip(is) {
                if STAY.contains(&was) {
                    assert_eq!(was, is, "{}: it stays", icon.id);
                    continue;
                }
                let shade = Hex::from_str_radix(&was[1..], 16).expect("a color");
                assert!(SHADES.concat().contains(&shade), "{}: {was} is on neither list", icon.id);
                assert_ne!(was, is, "{}: it follows", icon.id);
                met.insert(shade);
            }
        }
        assert_eq!(met.len(), SHADES.concat().len(), "each is some drawing's");
    }

    /// In the style whose color they're in, at its defaults, and where a style gives none, they're the shipped pictures.
    #[test]
    fn at_their_own_color_the_icons_are_the_shipped_pictures() {
        let [moon, hour, phantom, thieves] =
            [&FULL_MOON as &'static dyn crate::style::AppStyle, &DARK_HOUR, &crate::style::phantom::PHANTOM, &THIEVES]
                .map(|style| Look::build(&ThemeHalf::defaults(style)));
        for icon in &ICONS {
            let green = icon.settings[0].original == GREEN.original;
            let (own, other) = if green { (&hour, &moon) } else { (&moon, &hour) };
            for half in Appearance::BOTH {
                let drawn = |look| icon.draw(&IconValues::new(), look, half);
                for look in [own, &phantom, &thieves] {
                    assert_eq!(drawn(look), None, "{} in {half:?}", icon.id);
                }
                assert!(drawn(other).is_some(), "{} takes the other style's color", icon.id);
            }
            assert_eq!(by_hand(icon, icon.settings[0].original), picture(icon), "{} by hand", icon.id);
        }
    }

    /// Follow theme goes with either style's Primary color, in either half and Tone; Original doesn't.
    #[test]
    fn follow_theme_is_the_styles_primary_color() {
        let purple = rgb(0x9a4dff);
        for style in BOTH {
            let mut theme = ThemeHalf::defaults(style);
            assert!(theme.settings.set(PRIMARY, Value::Color(Some(purple))));
            let look = Look::build(&theme);
            for (icon, half) in ICONS.iter().flat_map(|icon| Appearance::BOTH.map(|half| (icon, half))) {
                assert_eq!(icon.draw(&IconValues::new(), &look, half), Some(by_hand(icon, purple)), "{} in {style}", icon.id);
                assert_eq!(icon.color("primary", &IconValues::new(), &look, half), Some(purple), "the swatch");
                let original = [("primary".to_owned(), Tint::Original)].into();
                assert_eq!(icon.draw(&original, &look, half), None, "{} in its own color", icon.id);
            }
        }
    }

    /// Whatever is picked, what's told from what in a drawing is told about as well as in the shipped one: the moon from the sky,
    /// the figure from the ground, its sheen from a dark one, and the wedge.
    #[test]
    fn the_figure_and_the_moon_stay_clear_at_any_pick() {
        // An icon, and pairs of colors in it.
        let pairs: [(&str, &[[&str; 2]]); 6] = [
            ("full-moon", &[["#cfe0ff", "#2d64e0"], ["#9dbbf0", "#0a1666"], ["#cfe0ff", "#05071a"], ["#7fb2ff", "#0a1666"]]),
            ("dark-hour", &[["#c6e65a", "#2c4a1c"], ["#8fbf3a", "#081208"], ["#c6e65a", "#040806"], ["#b9e85a", "#2c4a1c"]]),
            ("memento-mori", &[["#14a5ec", "#05071a"], ["#14a5ec", "#000"], ["#7fb2ff", "#16205a"]]),
            ("memento-mori-dark-hour", &[["#b9e85a", "#2c4a1c"], ["#c6e65a", "#081208"], ["#c6e65a", "#040806"]]),
            ("sea-of-souls", &[["#138fea", "#05071a"], ["#7fb2ff", "#16205a"], ["#7fb2ff", "#1a1fb8"]]),
            ("sea-of-souls-dark-hour", &[["#b9e85a", "#1f3d14"], ["#f4ff9a", "#4f7a22"], ["#b9e85a", "#040806"]]),
        ];
        let color = |hex: &str| match Rgb::parse(hex, crate::style::setting::Space::Srgb) {
            Some(rgb) => rgb.color(),
            None => rune::Color::BLACK,
        };
        for (id, pairs) in pairs {
            let icon = ICONS.iter().find(|icon| icon.id == id).expect("one of them");
            let was = colors(picture(icon));
            for pick in picks() {
                let drawn = by_hand(icon, pick);
                let is = colors(&drawn);
                for pair in pairs {
                    let now = pair.map(|c| color(is[was.iter().position(|w| *w == c).unwrap_or_else(|| panic!("{id} has {c}"))]));
                    let [then, now] = [pair.map(color), now].map(|[a, b]| contrast(a, b));
                    // Yellow ground is lighter, and so nearer to the sheen, which only a dark ground needs.
                    let least = if *pair == ["#7fb2ff", "#1a1fb8"] { 1.0 } else { then * 0.93 };
                    assert!(now >= least, "{id} at {}: {pair:?} is {now:.2}:1, was {then:.2}:1", pick.hex());
                }
            }
        }
    }

    /// A drawing at any pick is one Rune renders, and a color past sRGB is taken for the nearest in it.
    #[test]
    fn a_pick_past_srgb_is_drawn() {
        for icon in &ICONS {
            let svg = by_hand(icon, Rgb::DisplayP3([0, 255, 0]));
            assert!(rune::image::svg_rgba(svg.as_bytes(), 64).is_ok(), "{}", icon.id);
            assert!(!svg.contains("display-p3"));
        }
    }
}
