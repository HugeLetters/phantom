//! Persona 5's App icons ([design/icons](../../../../design/icons/README.md#picks)): every red of a drawing is a shade of
//! one *Primary color* (#1701), worked out as Phantom Thieves' palette works out its own ([`shade`]), so an icon in deep
//! reds is as deep in another color. Black, white and the greys stay. At the drawings' own red each icon is the
//! shipped picture.

use super::Tint;
use super::family::{Choice, Chosen, IconFamily, IconSetting, svg_color};
use crate::style::oklab::shade;
use crate::style::setting::Rgb;

/// What a style may give them.
pub struct Colors {
    pub primary: Rgb,
}

pub const PRIMARY: IconSetting<Colors> =
    IconSetting { key: "primary", label: "Primary color", default: Tint::Follow, original: RED, follows: |colors| colors.primary };

pub static PERSONA5: IconFamily<Colors> = IconFamily {
    id: "persona5",
    icons: &[
        "phantom-thief",
        "phantom-thief-alt",
        "phantom-thief-alt-2",
        "calling-card",
        "calling-card-alt",
        "calling-card-alt-2",
        "black-mask",
    ],
    settings: &[PRIMARY],
    draw,
};

/// The drawings' own red.
const RED: Rgb = Rgb::Srgb([0xe6, 0x00, 0x12]);
/// Every red in them.
const REDS: [Rgb; 5] =
    [RED, Rgb::Srgb([0xa8, 0x00, 0x0c]), Rgb::Srgb([0x7a, 0x00, 0x0b]), Rgb::Srgb([0x5c, 0x00, 0x07]), Rgb::Srgb([0x2a, 0x00, 0x04])];

fn draw(picture: &str, chosen: &Chosen<Colors>) -> Option<String> {
    let primary = match chosen.of(&PRIMARY) {
        Choice::Original => return None,
        Choice::Follow(colors) => colors.primary,
        Choice::ByHand(rgb) => rgb,
    };
    (primary != RED).then(|| recolored(picture, primary))
}

/// `picture` with each of its [`REDS`] as far from `primary` as it is from [`RED`]. In one pass, so a shade that comes to
/// another of the reds isn't taken for it.
fn recolored(picture: &str, primary: Rgb) -> String {
    const FILL: &str = "fill=\"";
    let shades = REDS.map(|red| (red.hex(), svg_color(Rgb::of(shade(red.color(), RED.color(), primary.color())))));
    let mut parts = picture.split(FILL);
    let mut out = String::with_capacity(picture.len() + 512);
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        out.push_str(FILL);
        match shades.iter().find_map(|(red, shade)| Some((shade, part.strip_prefix(red.as_str())?))) {
            Some((shade, rest)) => out.extend([shade.as_str(), rest]),
            None => out.push_str(part),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::icon::{AnyFamily, IconValues, square};
    use crate::style::theme::Appearance;
    use crate::style::{Look, ThemeHalf, thieves::THIEVES, thieves::palette};

    fn by_hand(rgb: Rgb) -> IconValues {
        [(PRIMARY.key.to_owned(), Tint::Color(rgb))].into()
    }

    fn pixels(svg: &str) -> Vec<u8> {
        rune::image::svg_rgba(svg.as_bytes(), 128).expect("renders").2.to_vec()
    }

    /// The reds listed are the reds there are: none is left in a drawing once it's blue, and what's black, white or
    /// grey is as it was.
    #[test]
    fn every_red_of_every_icon_is_a_shade_of_the_primary() {
        let look = Look::phantom(false);
        let fills = |svg: &str| -> Vec<String> {
            svg.split("fill=\"").skip(1).filter_map(|p| p.split('"').next()).filter(|c| c.starts_with('#')).map(str::to_owned).collect()
        };
        let channels = |hex: &str| match hex.len() {
            4 => [1, 2, 3].map(|i| u8::from_str_radix(&hex[i..=i].repeat(2), 16).unwrap()),
            _ => [1, 3, 5].map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()),
        };
        for icon in PERSONA5.icons {
            let picture = square::picture(icon).expect("it ships");
            let blue = PERSONA5.draw(icon, &by_hand(Rgb::Srgb([0x1e, 0x5b, 0xd8])), &look, Appearance::Light);
            let blue = blue.unwrap_or_else(|| panic!("{icon} is drawn"));
            let (was, is) = (fills(picture), fills(&blue));
            assert_eq!(was.len(), is.len(), "{icon}");
            let mut reds = 0;
            for (was, is) in was.iter().zip(&is) {
                let ([r, g, b], [r2, _, b2]) = (channels(was), channels(is));
                if r == g && g == b {
                    assert_eq!(was, is, "{icon}: a grey stays");
                } else {
                    reds += 1;
                    assert!(r > b && b2 > r2, "{icon}: {was} is blue as {is}");
                }
            }
            assert!(reds > 0, "{icon} has a red");
        }
    }

    /// At the drawings' own red, however it came, and where the style gives none, each is the shipped picture; and drawn
    /// all the same it would be, to the pixel.
    #[test]
    fn at_their_own_red_the_icons_are_the_shipped_pictures() {
        let [phantom, thieves] = [Look::phantom(false), Look::build(&ThemeHalf::defaults(&THIEVES))];
        for icon in PERSONA5.icons {
            for half in Appearance::BOTH {
                let drawn = |values: &IconValues, look| PERSONA5.draw(icon, values, look, half);
                assert_eq!(drawn(&IconValues::new(), &thieves), None, "{icon} follows Phantom Thieves' own red");
                assert_eq!(drawn(&IconValues::new(), &phantom), None, "{icon} has nothing to follow in Phantom's look");
                assert_eq!(drawn(&by_hand(RED), &phantom), None, "{icon} by hand");
            }
            let picture = square::picture(icon).expect("it ships");
            assert!(pixels(&recolored(picture, RED)) == pixels(picture), "{icon}");
        }
    }

    /// Follow theme goes with Phantom Thieves' Primary color, as the style shows it, in either half; Original doesn't.
    #[test]
    fn follow_theme_is_phantom_thieves_primary_color() {
        let blue = Rgb::Srgb([0x1e, 0x5b, 0xd8]);
        let mut theme = ThemeHalf::defaults(&THIEVES);
        assert!(theme.settings.set(palette::KEY, crate::style::setting::Value::Color(Some(blue))));
        let look = Look::build(&theme);
        for half in Appearance::BOTH {
            for icon in PERSONA5.icons {
                let followed = PERSONA5.draw(icon, &IconValues::new(), &look, half);
                assert!(followed.is_some() && followed == PERSONA5.draw(icon, &by_hand(blue), &look, half), "{icon} in {half:?}");
                let original = [(PRIMARY.key.to_owned(), Tint::Original)].into();
                assert_eq!(PERSONA5.draw(icon, &original, &look, half), None, "{icon} in its own red");
            }
            assert_eq!(PERSONA5.color(PRIMARY.key, &IconValues::new(), &look, half), Some(blue), "the swatch");
        }
    }

    /// A primary past sRGB is drawn keeping it, and one that is itself another of the reds is taken for the primary alone.
    #[test]
    fn a_p3_primary_keeps_p3_and_no_shade_is_shaded_twice() {
        let picture = square::picture("phantom-thief").expect("it ships");
        assert!(recolored(picture, Rgb::DisplayP3([0, 255, 0])).contains("color(display-p3 0 1 0)"));
        let deep = recolored(picture, REDS[1]);
        let count = |svg: &str, rgb: Rgb| svg.matches(&format!("fill=\"{}\"", rgb.hex())).count();
        assert_eq!(count(&deep, REDS[1]), count(picture, RED), "only the primary comes to it");
    }
}
