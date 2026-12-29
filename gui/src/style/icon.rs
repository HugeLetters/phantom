//! The settings App icons have of their own (#417, #1701). A family of icons owns them, with how it's drawn, and a style
//! may give it colors ([`family`]); the App icon's Edit… sheet shows them, a Light and a Dark value each, and they're kept
//! in `gui.json` under [`SETTING`], outside any theme, as the App icon is.

pub mod family;
pub mod ghost;
pub mod persona5;
pub mod square;

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use family::{AnyFamily, IconColors, Row};

use super::setting::Rgb;
use super::theme::Appearance;

/// The key of every icon's settings in `gui.json`.
pub const SETTING: &str = "app_icon_settings";

/// What a family's color setting holds in one half: the icon's own colors, the colors of the look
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

/// One half's values of a family's settings, by key; a key not there holds its default.
pub type IconValues = BTreeMap<String, Tint>;

/// A family's values, a Light and a Dark half, as `gui.json` keeps them.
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

/// Every family's settings, by its id.
pub type IconSettings = BTreeMap<String, IconHalves>;

/// The value the setting `key` of `family` holds in `half`: its default unless set.
pub fn tint(settings: &IconSettings, family: &str, half: Appearance, key: &str) -> Tint {
    let set = settings.get(family).and_then(|h| h.get(half).get(key)).copied();
    set.or_else(|| default(family, key)).unwrap_or(Tint::Original)
}

fn default(family: &str, key: &str) -> Option<Tint> {
    find(family)?.rows().iter().find(|row| row.key == key).map(|row| row.default)
}

/// `settings` as `gui.json` keeps them: only what isn't at its default, of the families there are and the settings they
/// have; nothing at all for a family left at its defaults.
pub fn stored(settings: &IconSettings) -> IconSettings {
    let mut kept = IconSettings::new();
    for (id, halves) in settings {
        let keep = |values: &IconValues| -> IconValues {
            values.iter().filter(|(k, v)| default(id, k).is_some_and(|d| d != **v)).map(|(k, v)| (k.clone(), *v)).collect()
        };
        let halves = IconHalves { light: keep(&halves.light), dark: keep(&halves.dark) };
        if halves != IconHalves::default() {
            kept.insert(id.clone(), halves);
        }
    }
    kept
}

/// Every icon family there is.
pub fn families() -> &'static [&'static dyn AnyFamily] {
    static FAMILIES: [&dyn AnyFamily; 2] = [&ghost::GHOST, &persona5::PERSONA5];
    &FAMILIES
}

/// The family `gui.json` names `id`.
pub fn find(id: &str) -> Option<&'static dyn AnyFamily> {
    families().iter().copied().find(|family| family.id() == id)
}

/// The family the icon `icon` is of, if it has settings.
pub fn family_of(icon: &str) -> Option<&'static dyn AnyFamily> {
    families().iter().copied().find(|family| family.icons().contains(&icon))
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
        assert!(stored(&[("persona5".to_owned(), primary(Tint::Follow))].into()).is_empty(), "Persona 5's follow by default");
        assert_eq!(stored(&[("persona5".to_owned(), primary(Tint::Original))].into()).len(), 1, "and not by choice alone");
        let mut original = kept.clone();
        original.get_mut("phantom").unwrap().dark.insert("tile".into(), Tint::Original);
        assert!(stored(&original).is_empty(), "an icon at its defaults is kept as nothing");
    }

    /// A family's names in `gui.json` are its own, and its icons ship and are no other's.
    #[test]
    fn every_family_is_well_formed() {
        let mut seen: Vec<&str> = Vec::new();
        for (i, family) in families().iter().enumerate() {
            assert!(families()[..i].iter().all(|other| other.id() != family.id()), "{} twice", family.id());
            let keys: Vec<_> = family.rows().iter().map(|row| row.key).collect();
            assert!(keys.iter().enumerate().all(|(i, key)| !keys[..i].contains(key)), "{}: {keys:?}", family.id());
            for icon in family.icons() {
                assert!(square::picture(icon).is_some(), "{icon} ships");
                assert!(!seen.contains(icon), "{icon} is of two families");
                seen.push(icon);
            }
        }
    }
}
