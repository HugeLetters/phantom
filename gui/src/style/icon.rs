//! The settings App icons have of their own (#417, #1701), a Light and a Dark value each. Every icon is on its own:
//!
//! - **An icon** ([`Icon`]) owns its drawing, its settings, and which colors it takes: `Colors`, the values its drawing
//!   takes from a style. Icons that look alike may share code, and so a `Colors`, but never a setting's value or a registration.
//! - **A style** may register colors for an icon ([`IconColors::register`], from
//!   [`AppStyle::icon_colors`](super::AppStyle::icon_colors)). It can't add a setting or draw.
//!
//! The App icon's Edit… sheet shows the settings, and they're kept in `gui.json` under [`SETTING`], outside any theme,
//! as the App icon is.

pub mod ghost;
pub mod persona3;
pub mod persona5;
pub mod square;

use std::any::Any;
use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Look;
use super::setting::{Resolved, Rgb};
use super::theme::Appearance;

/// The key of every icon's settings in `gui.json`.
pub const SETTING: &str = "app_icon_settings";

/// Every App icon with settings of its own.
pub fn icons() -> impl Iterator<Item = &'static dyn AnyIcon> {
    std::iter::once(&ghost::GHOST as &dyn AnyIcon)
        .chain(persona3::ICONS.iter().map(|icon| icon as &dyn AnyIcon))
        .chain(persona5::ICONS.iter().map(|icon| icon as &dyn AnyIcon))
}

/// The icon with settings that's `id`.
pub fn find(id: &str) -> Option<&'static dyn AnyIcon> {
    icons().find(|icon| icon.id() == id)
}

/// An App icon with settings of its own. `Colors` is what its drawing takes from a style.
pub struct Icon<Colors: 'static> {
    /// Its id in the icons' manifest, and its name in `gui.json`.
    pub id: &'static str,
    pub settings: &'static [ColorSetting<Colors>],
    /// Its shipped `picture` (an SVG) in the colors `chosen`.
    pub draw: fn(picture: &str, chosen: &Chosen<Colors>) -> String,
}

/// A color setting of an icon, a row of its Edit… sheet: Original, Follow theme or a color set by hand.
pub struct ColorSetting<Colors: 'static> {
    /// Its name in `gui.json`; never changes.
    pub key: &'static str,
    pub label: &'static str,
    /// What it holds until it's set.
    pub starts_as: Tint,
    /// The color Original stands for.
    pub original: Rgb,
    /// The color Follow theme stands for.
    pub from_style: fn(&Colors) -> Rgb,
}

/// What an icon is drawn with in one half.
pub struct Chosen<'a, Colors> {
    pub half: Appearance,
    /// Whether the look the half shows is a dark one, which either half may show.
    pub dark: bool,
    /// What that look's style gives the icon; `None` if it registered nothing for it.
    style: Option<Colors>,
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

impl<Colors> Chosen<'_, Colors> {
    pub fn of(&self, setting: &ColorSetting<Colors>) -> Choice<'_, Colors> {
        match (self.values.get(setting.key).copied().unwrap_or(setting.starts_as), &self.style) {
            (Tint::Color(rgb), _) => Choice::ByHand(rgb),
            (Tint::Follow, Some(colors)) => Choice::Follow(colors),
            (Tint::Follow, None) | (Tint::Original, _) => Choice::Original,
        }
    }

    /// The color `setting` comes to.
    pub fn color(&self, setting: &ColorSetting<Colors>) -> Rgb {
        match self.of(setting) {
            Choice::Original => setting.original,
            Choice::Follow(colors) => (setting.from_style)(colors),
            Choice::ByHand(rgb) => rgb,
        }
    }
}

/// The half of a theme an icon is shown in, as a style's function gets it.
pub struct StyleHalf<'a> {
    /// What the style's settings come to.
    pub settings: &'a Resolved,
    pub half: Appearance,
}

/// The colors a style gives App icons, each icon's by a function of its own.
#[derive(Default)]
pub struct IconColors {
    /// By the icon's id: its `fn(&StyleHalf) -> Colors`.
    registered: Vec<(&'static str, Box<dyn Any>)>,
}

impl IconColors {
    pub fn register<Colors>(&mut self, icon: &'static Icon<Colors>, colors: fn(&StyleHalf) -> Colors) {
        debug_assert!(self.of(icon).is_none(), "{} registered twice", icon.id);
        self.registered.push((icon.id, Box::new(colors)));
    }

    fn of<Colors>(&self, icon: &Icon<Colors>) -> Option<fn(&StyleHalf) -> Colors> {
        let (_, colors) = self.registered.iter().find(|(id, _)| *id == icon.id)?;
        colors.downcast_ref().copied()
    }
}

/// What the Edit… sheet lists of a [`ColorSetting`].
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub key: &'static str,
    pub label: &'static str,
    pub starts_as: Tint,
}

/// An [`Icon`] as the app has it, whatever its `Colors`.
pub trait AnyIcon: Sync {
    fn id(&self) -> &'static str;
    fn rows(&self) -> Vec<Row>;
    /// Whether `look`'s style gives it colors, so Follow theme has something to follow.
    fn can_follow(&self, look: &Look) -> bool;
    /// It drawn with `values` in `half`, which shows `look`, as an SVG; `None` where that's the shipped picture.
    fn draw(&self, values: &IconValues, look: &Look, half: Appearance) -> Option<String>;
    /// The color of the setting `key`'s swatch there; `None` if it has no such setting.
    fn color(&self, key: &str, values: &IconValues, look: &Look, half: Appearance) -> Option<Rgb>;
}

impl<Colors> Icon<Colors> {
    /// What `look`'s style gives it in `half`.
    pub fn colors(&self, look: &Look, half: Appearance) -> Option<Colors> {
        look.icon_colors.of(self).map(|colors| colors(&StyleHalf { settings: &look.resolved, half }))
    }

    fn chosen<'a>(&self, values: &'a IconValues, look: &Look, half: Appearance) -> Chosen<'a, Colors> {
        Chosen { half, dark: look.ui.tokens().dark, style: self.colors(look, half), values }
    }
}

impl<Colors> AnyIcon for Icon<Colors> {
    fn id(&self) -> &'static str {
        self.id
    }

    fn rows(&self) -> Vec<Row> {
        self.settings.iter().map(|&ColorSetting { key, label, starts_as, .. }| Row { key, label, starts_as }).collect()
    }

    fn can_follow(&self, look: &Look) -> bool {
        look.icon_colors.of(self).is_some()
    }

    fn draw(&self, values: &IconValues, look: &Look, half: Appearance) -> Option<String> {
        let picture = square::picture(self.id)?;
        let drawn = (self.draw)(picture, &self.chosen(values, look, half));
        (drawn != picture).then_some(drawn)
    }

    fn color(&self, key: &str, values: &IconValues, look: &Look, half: Appearance) -> Option<Rgb> {
        let setting = self.settings.iter().find(|setting| setting.key == key)?;
        Some(self.chosen(values, look, half).color(setting))
    }
}

/// A color as a drawing writes it: `#rrggbb` for one in sRGB, CSS's `color(display-p3 r g b)`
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

/// What an icon's color setting holds in one half: the icon's own colors, the colors of the look
/// that half shows, or one set by hand. Kept as `"original"`, `"follow"` or a color as [`Rgb`]
/// keeps it (`{"srgb": [r, g, b]}` or `{"display_p3": [r, g, b]}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Original,
    Follow,
    Color(Rgb),
}

impl Serialize for Tint {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Tint::Original => s.serialize_str("original"),
            Tint::Follow => s.serialize_str("follow"),
            Tint::Color(rgb) => rgb.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Tint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Tint, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Word(String),
            Color(Rgb),
        }
        match Stored::deserialize(d)? {
            Stored::Word(word) if word == "original" => Ok(Tint::Original),
            Stored::Word(word) if word == "follow" => Ok(Tint::Follow),
            Stored::Word(word) => Err(serde::de::Error::custom(format!("{word:?} is no tint: \"original\", \"follow\" or a color"))),
            Stored::Color(rgb) => Ok(Tint::Color(rgb)),
        }
    }
}

/// One half's values of an icon's settings, by key; a key not there holds what the setting starts as.
pub type IconValues = BTreeMap<String, Tint>;

/// An icon's values, a Light and a Dark half, as `gui.json` keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IconHalves {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub light: IconValues,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub dark: IconValues,
}

impl IconHalves {
    pub fn get(&self, half: Appearance) -> &IconValues {
        match half {
            Appearance::Light => &self.light,
            Appearance::Dark => &self.dark,
        }
    }

    pub fn get_mut(&mut self, half: Appearance) -> &mut IconValues {
        match half {
            Appearance::Light => &mut self.light,
            Appearance::Dark => &mut self.dark,
        }
    }
}

/// Every icon's settings, by the icon's id.
pub type IconSettings = BTreeMap<String, IconHalves>;

/// The value of `key` in `half` of `icon`'s settings: what it starts as unless set.
pub fn tint(settings: &IconSettings, icon: &str, half: Appearance, key: &str) -> Tint {
    let set = settings.get(icon).and_then(|h| h.get(half).get(key)).copied();
    set.or_else(|| starts_as(icon, key)).unwrap_or(Tint::Original)
}

fn starts_as(icon: &str, key: &str) -> Option<Tint> {
    find(icon)?.rows().iter().find(|row| row.key == key).map(|row| row.starts_as)
}

/// `settings` as `gui.json` keeps them: only what isn't as it starts, of the icons and keys there
/// are; nothing at all for an icon left at its defaults.
pub fn stored(settings: &IconSettings) -> IconSettings {
    let mut kept = IconSettings::new();
    for (id, halves) in settings {
        let keep = |values: &IconValues| -> IconValues {
            values.iter().filter(|(k, v)| starts_as(id, k).is_some_and(|start| start != **v)).map(|(k, v)| (k.clone(), *v)).collect()
        };
        let halves = IconHalves { light: keep(&halves.light), dark: keep(&halves.dark) };
        if halves != IconHalves::default() {
            kept.insert(id.clone(), halves);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tint_is_kept_as_a_word_or_a_color() {
        let green = Rgb::display_p3([0.0, 1.0, 0.0]).unwrap();
        for (tint, json) in [
            (Tint::Original, "\"original\""),
            (Tint::Follow, "\"follow\""),
            (Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0])), r#"{"srgb":[63,126,208]}"#),
            (Tint::Color(green), r#"{"display_p3":[0,255,0]}"#),
        ] {
            assert_eq!(serde_json::to_string(&tint).unwrap(), json);
            assert_eq!(serde_json::from_str::<Tint>(json).unwrap(), tint);
        }
        for bad in [
            "\"blue\"",
            "\"#3f7ed0\"",
            "[63,126,208]",
            "7",
            "\"color(display-p3 0 1 0)\"",
            r#"{"srgb":[63,126,256]}"#,
            r#"{"srgb":[63,126]}"#,
            r#"{"display_p3":[0,1.5,0]}"#,
        ] {
            assert!(serde_json::from_str::<Tint>(bad).is_err(), "{bad} is refused");
        }
    }

    #[test]
    fn only_what_is_not_the_default_is_kept() {
        let mut settings = IconSettings::new();
        let mut halves = IconHalves::default();
        halves.light.insert("tile".into(), Tint::Original);
        halves.dark.insert("tile".into(), Tint::Follow);
        halves.dark.insert("nonsense".into(), Tint::Follow);
        settings.insert("phantom".into(), halves);
        settings.insert("dark-hour".into(), IconHalves { light: [("tile".into(), Tint::Follow)].into(), ..Default::default() });
        let kept = stored(&settings);
        assert_eq!(serde_json::to_value(&kept).unwrap(), serde_json::json!({"phantom": {"dark": {"tile": "follow"}}}));
        let primary = |tint| IconHalves { light: [("primary".into(), tint)].into(), ..Default::default() };
        assert!(stored(&[("black-mask".to_owned(), primary(Tint::Follow))].into()).is_empty(), "Persona 5's start following");
        assert_eq!(stored(&[("black-mask".to_owned(), primary(Tint::Original))].into()).len(), 1, "and are Original by choice");
        let mut original = kept.clone();
        original.get_mut("phantom").unwrap().dark.insert("tile".into(), Tint::Original);
        assert!(stored(&original).is_empty(), "an icon at its defaults is kept as nothing");
    }

    /// An icon's id is its own and ships, and so is each key among its settings.
    #[test]
    fn every_icon_is_well_formed() {
        let mut ids = std::collections::BTreeSet::new();
        for icon in icons() {
            assert!(square::picture(icon.id()).is_some(), "{} ships", icon.id());
            assert!(ids.insert(icon.id()), "{} twice", icon.id());
            let keys: std::collections::BTreeSet<_> = icon.rows().iter().map(|row| row.key).collect();
            assert_eq!(keys.len(), icon.rows().len(), "{}", icon.id());
        }
    }

    /// Made-up colors: a light.
    struct Lit {
        light: Rgb,
    }

    const OWN: Rgb = Rgb::Srgb([1, 2, 3]);
    const LIGHT: ColorSetting<Lit> =
        ColorSetting { key: "light", label: "Light", starts_as: Tint::Follow, original: OWN, from_style: |lit| lit.light };
    /// Two icons that take them, the second drawn its own way, with a setting more.
    static LAMP: Icon<Lit> = Icon { id: "full-moon", settings: &[LIGHT], draw: |_, chosen| chosen.color(&LIGHT).hex() };
    const SHADE: ColorSetting<Lit> = ColorSetting { key: "shade", label: "Shade", starts_as: Tint::Original, ..LIGHT };
    static SHADED: Icon<Lit> = Icon {
        id: "dark-hour",
        settings: &[LIGHT, SHADE],
        draw: |picture, chosen| match chosen.of(&SHADE) {
            Choice::Original => picture.to_owned(),
            Choice::Follow(_) | Choice::ByHand(_) => format!("{} on {}", chosen.color(&LIGHT).hex(), chosen.color(&SHADE).hex()),
        },
    };

    fn set(key: &str, tint: Tint) -> IconValues {
        [(key.to_owned(), tint)].into()
    }

    /// The function a style registers for an icon is asked for the half, with what its settings come to, and colors that icon
    /// alone, drawing and swatch alike. A color by hand and Original go past it, and what comes out as the shipped picture is
    /// no drawing.
    #[test]
    fn an_icon_draws_with_what_the_style_registered_for_it() {
        let mut look = Look::phantom(false);
        look.icon_colors.register(&LAMP, |look| Lit {
            light: match look.half {
                Appearance::Light => look.settings.color("accent").expect("Phantom's"),
                Appearance::Dark => Rgb::Srgb([0; 3]),
            },
        });
        let accent = look.resolved.color("accent").unwrap();
        let [light, dark] = Appearance::BOTH;
        let red = Rgb::Srgb([0xff, 0, 0]);
        assert_eq!(LAMP.draw(&IconValues::new(), &look, light), Some(accent.hex()));
        assert_eq!(LAMP.draw(&set("light", Tint::Follow), &look, dark).as_deref(), Some("#000000"));
        assert_eq!(LAMP.color("light", &IconValues::new(), &look, light), Some(accent));
        assert_eq!(LAMP.draw(&set("light", Tint::Color(red)), &look, light).as_deref(), Some("#ff0000"));
        assert_eq!(LAMP.draw(&set("light", Tint::Original), &look, light), Some(OWN.hex()));
        assert_eq!(LAMP.color("shade", &IconValues::new(), &look, light), None, "another icon's setting");
        assert_eq!(SHADED.draw(&IconValues::new(), &look, light), None, "the shipped picture");

        let shaded = set("shade", Tint::Color(red));
        assert!(LAMP.can_follow(&look) && !SHADED.can_follow(&look), "one's registration is no other's");
        assert_eq!(SHADED.draw(&shaded, &look, light), Some(format!("{} on #ff0000", OWN.hex())));
        look.icon_colors.register(&SHADED, |_| Lit { light: Rgb::Srgb([0xff; 3]) });
        assert_eq!(SHADED.draw(&shaded, &look, light).as_deref(), Some("#ffffff on #ff0000"), "other colors than its look-alike");
        assert_eq!(LAMP.draw(&IconValues::new(), &look, light), Some(accent.hex()));
    }

    /// Where the style registered nothing for it, whatever it gives others, an icon follows nothing: its own colors.
    #[test]
    fn an_icon_no_style_registered_for_keeps_its_own() {
        let look = Look::phantom(true);
        assert!(!LAMP.can_follow(&look));
        assert_eq!(LAMP.draw(&set("light", Tint::Follow), &look, Appearance::Light), Some(OWN.hex()));
        assert_eq!(LAMP.color("light", &set("light", Tint::Follow), &look, Appearance::Light), Some(OWN));
        assert_eq!(LAMP.draw(&set("light", Tint::Color(Rgb::Srgb([0; 3]))), &look, Appearance::Light).as_deref(), Some("#000000"));
    }
}
