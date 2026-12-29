//! An icon family: App icons with settings of their own, and what a style may color them with (#417, #1701).
//!
//! - **The family** ([`IconFamily`]) owns how its icons are drawn, their settings, and a type of its own, `Colors`: what
//!   a style may fill in. It knows no style.
//! - **A style** registers a function that fills a family's `Colors` in ([`IconColors::register`], from
//!   [`AppStyle::icon_colors`](crate::style::AppStyle::icon_colors)). It can't add a setting or draw.
//! - **Follow theme** is a setting's value that takes the style's color. Where the style registers nothing it comes to
//!   [`Choice::Original`], which every family has to draw.

use std::any::Any;

use super::{IconValues, Tint, square};
use crate::style::Look;
use crate::style::setting::{Resolved, Rgb};
use crate::style::theme::Appearance;

/// App icons drawn alike, with the same settings. A half's settings are the family's, whichever of its icons shows.
pub struct IconFamily<Colors: 'static> {
    /// Its name in `gui.json`; never changes.
    pub id: &'static str,
    /// Its icons, by their ids in the icons' manifest.
    pub icons: &'static [&'static str],
    pub settings: &'static [IconSetting<Colors>],
    /// An icon's shipped `picture` (an SVG) in the colors `chosen`; `None` where that's the picture as it is.
    pub draw: fn(picture: &str, chosen: &Chosen<Colors>) -> Option<String>,
}

/// A color setting of a family, a row of the App icon's Edit… sheet: Original, Follow theme or a color set by hand.
pub struct IconSetting<Colors: 'static> {
    /// Its name in `gui.json`; never changes.
    pub key: &'static str,
    pub label: &'static str,
    /// What it holds until it's set.
    pub default: Tint,
    /// The color its swatch shows for Original.
    pub original: Rgb,
    /// The color its swatch shows for Follow theme.
    pub follows: fn(&Colors) -> Rgb,
}

/// What a family draws an icon with, in one half.
pub struct Chosen<'a, Colors> {
    pub half: Appearance,
    /// Whether the look it shows is a dark one, which either half may show.
    pub dark: bool,
    /// What the half's style filled in; `None` if it registered nothing for the family.
    pub style: Option<&'a Colors>,
    values: &'a IconValues,
}

/// What a setting comes to in one half.
pub enum Choice<'a, Colors> {
    /// The icon's own colors: set so, or following a style that gives none.
    Original,
    /// What the half's style gives.
    Follow(&'a Colors),
    ByHand(Rgb),
}

impl<'a, Colors> Chosen<'a, Colors> {
    pub fn of(&self, setting: &IconSetting<Colors>) -> Choice<'a, Colors> {
        match (self.values.get(setting.key).copied().unwrap_or(setting.default), self.style) {
            (Tint::Color(rgb), _) => Choice::ByHand(rgb),
            (Tint::Follow, Some(colors)) => Choice::Follow(colors),
            (Tint::Follow, None) | (Tint::Original, _) => Choice::Original,
        }
    }
}

/// The half of a theme an icon is shown in, as a style's function gets it.
pub struct StyleHalf<'a> {
    /// What the style's settings come to.
    pub settings: &'a Resolved,
    pub half: Appearance,
    /// Whether the look is a dark one, which either half may show.
    pub dark: bool,
}

/// The colors a style gives icons: a function for each family it colors.
#[derive(Default)]
pub struct IconColors {
    /// By the family's id: its `fn(&StyleHalf) -> Colors`.
    registered: Vec<(&'static str, Box<dyn Any>)>,
}

impl IconColors {
    pub fn register<Colors>(&mut self, family: &'static IconFamily<Colors>, colors: fn(&StyleHalf) -> Colors) {
        debug_assert!(self.registered.iter().all(|(id, _)| *id != family.id), "{} registered twice", family.id);
        self.registered.push((family.id, Box::new(colors)));
    }

    fn of<Colors>(&self, family: &IconFamily<Colors>) -> Option<fn(&StyleHalf) -> Colors> {
        let (_, colors) = self.registered.iter().find(|(id, _)| *id == family.id)?;
        colors.downcast_ref().copied()
    }
}

/// What the Edit… sheet lists of an [`IconSetting`].
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub key: &'static str,
    pub label: &'static str,
    pub default: Tint,
}

/// A family as the app has it, whatever its `Colors`: every [`IconFamily`] is one.
pub trait AnyFamily: Sync {
    fn id(&self) -> &'static str;
    fn icons(&self) -> &'static [&'static str];
    fn rows(&self) -> Vec<Row>;
    /// Whether `look`'s style gives it colors, so Follow theme has something to follow.
    fn can_follow(&self, look: &Look) -> bool;
    /// `icon` drawn with `values` in `half`, which shows `look`, as an SVG; `None` for the shipped picture as it is.
    fn draw(&self, icon: &str, values: &IconValues, look: &Look, half: Appearance) -> Option<String>;
    /// The color of the setting `key`'s swatch there.
    fn color(&self, key: &str, values: &IconValues, look: &Look, half: Appearance) -> Option<Rgb>;
}

impl<Colors> IconFamily<Colors> {
    /// What `look`'s style gives it in `half`.
    pub fn colors(&self, look: &Look, half: Appearance) -> Option<Colors> {
        let colors = look.icon_colors.of(self)?;
        Some(colors(&StyleHalf { settings: &look.resolved, half, dark: look.dark() }))
    }
}

impl<Colors> AnyFamily for IconFamily<Colors> {
    fn id(&self) -> &'static str {
        self.id
    }

    fn icons(&self) -> &'static [&'static str] {
        self.icons
    }

    fn rows(&self) -> Vec<Row> {
        self.settings.iter().map(|&IconSetting { key, label, default, .. }| Row { key, label, default }).collect()
    }

    fn can_follow(&self, look: &Look) -> bool {
        look.icon_colors.of(self).is_some()
    }

    fn draw(&self, icon: &str, values: &IconValues, look: &Look, half: Appearance) -> Option<String> {
        let style = self.colors(look, half);
        (self.draw)(square::picture(icon)?, &Chosen { half, dark: look.dark(), style: style.as_ref(), values })
    }

    fn color(&self, key: &str, values: &IconValues, look: &Look, half: Appearance) -> Option<Rgb> {
        let setting = self.settings.iter().find(|setting| setting.key == key)?;
        let style = self.colors(look, half);
        Some(match (Chosen { half, dark: look.dark(), style: style.as_ref(), values }).of(setting) {
            Choice::Original => setting.original,
            Choice::Follow(colors) => (setting.follows)(colors),
            Choice::ByHand(rgb) => rgb,
        })
    }
}

/// A color as a drawing writes it: `#rrggbb` for one in sRGB, CSS's `color(display-p3 r g b)`
/// for one past it, which the drawing keeps ([`wide`](crate::platform::app_icon::wide::wide)).
pub fn svg_color(rgb: Rgb) -> String {
    match rgb {
        Rgb::Srgb(_) => rgb.hex(),
        Rgb::DisplayP3(bytes) => {
            let [r, g, b] = bytes.map(|c| format!("{:.4}", f64::from(c) / 255.0).trim_end_matches('0').trim_end_matches('.').to_owned());
            format!("color(display-p3 {r} {g} {b})")
        }
    }
}

#[cfg(test)]
mod tests {
    use kit::style::setting::{Setting, Value, Values};
    use kit::style::{Built, Parent, Style};

    use super::*;
    use crate::style::tests::SAMPLE;
    use crate::style::{AppStyle, ThemeHalf};

    /// A made-up family: a lamp with a light.
    struct Lamp {
        light: Rgb,
    }

    const OWN: Rgb = Rgb::Srgb([1, 2, 3]);
    const LIGHT: IconSetting<Lamp> =
        IconSetting { key: "light", label: "Light", default: Tint::Follow, original: OWN, follows: |lamp| lamp.light };
    static LAMP: IconFamily<Lamp> = IconFamily {
        id: "lamp",
        icons: &["full-moon"],
        settings: &[LIGHT],
        draw: |_, chosen| match chosen.of(&LIGHT) {
            Choice::Original => None,
            Choice::Follow(lamp) => Some(format!("{} given in {:?}", lamp.light.hex(), chosen.half)),
            Choice::ByHand(rgb) => Some(format!("{} by hand", rgb.hex())),
        },
    };

    /// A made-up style, Sample but for the light it gives the lamp: its Accent in Light, black in Dark.
    struct Lit;
    static LIT: Lit = Lit;

    impl Style for Lit {
        fn id(&self) -> &'static str {
            "lit"
        }
        fn name(&self) -> &'static str {
            "Lit"
        }
        fn settings(&self) -> &'static [Setting] {
            SAMPLE.settings()
        }
        fn build(&self, settings: &Values, parent: Parent) -> Built {
            SAMPLE.build(settings, parent)
        }
    }

    impl AppStyle for Lit {
        fn icon_colors(&self, icons: &mut IconColors) {
            icons.register(&LAMP, |look| Lamp {
                light: match look.half {
                    Appearance::Light => look.settings.color("accent").expect("Sample's"),
                    Appearance::Dark => Rgb::Srgb([0; 3]),
                },
            });
        }
    }

    fn set(tint: Tint) -> IconValues {
        [("light".to_owned(), tint)].into()
    }

    /// The registered function is asked for the half, with what the style's settings come to, and colors the drawing
    /// and the swatch alike; a color by hand and Original go past it.
    #[test]
    fn a_family_draws_with_what_the_style_registered() {
        let green = Rgb::Srgb([0, 0xff, 0]);
        let mut theme = ThemeHalf::defaults(&LIT);
        assert!(theme.settings.set("accent", Value::Color(Some(green))));
        let look = Look::build(&theme);
        let (light, dark) = (Appearance::Light, Appearance::Dark);
        assert!(LAMP.can_follow(&look));
        for followed in [IconValues::new(), set(Tint::Follow)] {
            assert_eq!(LAMP.draw("full-moon", &followed, &look, light).as_deref(), Some("#00ff00 given in Light"));
            assert_eq!(LAMP.draw("full-moon", &followed, &look, dark).as_deref(), Some("#000000 given in Dark"));
            assert_eq!(LAMP.color("light", &followed, &look, light), Some(green));
        }
        let red = Rgb::Srgb([0xff, 0, 0]);
        assert_eq!(LAMP.draw("full-moon", &set(Tint::Color(red)), &look, light).as_deref(), Some("#ff0000 by hand"));
        assert_eq!(LAMP.color("light", &set(Tint::Color(red)), &look, light), Some(red));
        assert_eq!(LAMP.draw("full-moon", &set(Tint::Original), &look, light), None);
        assert_eq!(LAMP.color("light", &set(Tint::Original), &look, light), Some(OWN));
    }

    /// Where the style registers nothing for it, or only for another family, it follows nothing: its own colors. A color
    /// by hand is drawn all the same.
    #[test]
    fn a_family_no_style_registered_for_falls_back_to_its_own_colors() {
        for look in [Look::build(&ThemeHalf::defaults(&SAMPLE)), Look::phantom(true)] {
            assert!(!LAMP.can_follow(&look));
            assert_eq!(LAMP.draw("full-moon", &set(Tint::Follow), &look, Appearance::Light), None);
            assert_eq!(LAMP.color("light", &set(Tint::Follow), &look, Appearance::Light), Some(OWN));
            let red = set(Tint::Color(Rgb::Srgb([0xff, 0, 0])));
            assert_eq!(LAMP.draw("full-moon", &red, &look, Appearance::Light).as_deref(), Some("#ff0000 by hand"));
        }
    }
}
