//! The App icons a style draws from settings of their own (#417): Phantom's ghost on a tile of any
//! color. A style owns its icons and their settings ([`AppStyle::icons`](super::AppStyle::icons)); the App icon's
//! Edit… sheet shows them, a Light and a Dark value each, and they're kept in `gui.json`
//! under [`SETTING`], outside any theme, as the App icon is. An icon whose settings are all
//! their defaults is the shipped picture, untouched.

pub mod ghost;
pub mod square;

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Look;
use super::setting::Rgb;
use super::theme::Appearance;

/// The key of every icon's settings in `gui.json`.
pub const SETTING: &str = "app_icon_settings";

/// What an icon's color setting holds in one half: the icon's own colors, the colors of the look
/// that half shows, or one set by hand. Kept as `"original"`, `"follow"` or a color as [`Rgb`]
/// keeps it (`{"srgb": [r, g, b]}` or `{"display_p3": [r, g, b]}`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tint {
    #[default]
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

/// A color setting of an icon.
#[derive(Debug)]
pub struct IconSetting {
    /// Its name in `gui.json`; never changes.
    pub key: &'static str,
    /// What the Customize sheet calls it.
    pub label: &'static str,
}

/// One half's values of an icon's settings, by key; a key not there holds [`Tint::Original`].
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

/// The value of `key` in `half` of `icon`'s settings: Original unless set.
pub fn tint(settings: &IconSettings, icon: &str, half: Appearance, key: &str) -> Tint {
    settings.get(icon).and_then(|h| h.get(half).get(key)).copied().unwrap_or_default()
}

/// `settings` as `gui.json` keeps them: only what isn't Original, of the icons and keys a style
/// declares; nothing at all for an icon left at its defaults.
pub fn stored(settings: &IconSettings) -> IconSettings {
    let mut kept = IconSettings::new();
    for (id, halves) in settings {
        let Some(icon) = find(id) else { continue };
        let keep = |values: &IconValues| -> IconValues {
            values
                .iter()
                .filter(|(k, v)| **v != Tint::Original && icon.settings.iter().any(|s| s.key == k.as_str()))
                .map(|(k, v)| (k.clone(), *v))
                .collect()
        };
        let halves = IconHalves { light: keep(&halves.light), dark: keep(&halves.dark) };
        if halves != IconHalves::default() {
            kept.insert(id.clone(), halves);
        }
    }
    kept
}

/// An App icon a style draws from its settings.
pub struct StyleIcon {
    /// Its id in the icons' manifest.
    pub id: &'static str,
    pub settings: &'static [IconSetting],
    /// Whether `look`'s style gives the icon colors in `half`, so Follow theme has something to
    /// follow.
    pub follows: fn(look: &Look, half: Appearance) -> bool,
    /// The icon drawn with `values` in `half`, which shows `look`, as an SVG; `None` for the
    /// shipped picture as it is.
    pub draw: fn(values: &IconValues, look: &Look, half: Appearance) -> Option<String>,
    /// The color the setting `key` comes to with `values` where `look` shows, as its swatch shows it.
    pub color: fn(key: &str, values: &IconValues, look: &Look, half: Appearance) -> Rgb,
}

/// What a style can color of Phantom's ghost, all of it or nothing ([`super::AppStyle::icon_ghost`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GhostColors {
    pub tile: Rgb,
    pub ghost: Rgb,
    pub eyes: Rgb,
}

/// What `look`'s style gives the ghost's icon in `half`.
pub fn ghost_colors(look: &Look, half: Appearance) -> Option<GhostColors> {
    super::find(look.style)?.icon_ghost(&look.resolved, half)
}

/// The icon with settings that's `id`.
pub fn find(id: &str) -> Option<&'static StyleIcon> {
    super::styles().iter().flat_map(|style| style.icons()).find(|icon| icon.id == id)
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
    fn only_what_is_not_original_is_kept() {
        let mut settings = IconSettings::new();
        let mut halves = IconHalves::default();
        halves.light.insert("tile".into(), Tint::Original);
        halves.dark.insert("tile".into(), Tint::Follow);
        halves.dark.insert("nonsense".into(), Tint::Follow);
        settings.insert("phantom".into(), halves);
        settings.insert("dark-hour".into(), IconHalves { light: [("tile".into(), Tint::Follow)].into(), ..Default::default() });
        let kept = stored(&settings);
        assert_eq!(serde_json::to_value(&kept).unwrap(), serde_json::json!({"phantom": {"dark": {"tile": "follow"}}}));
        let mut original = kept.clone();
        original.get_mut("phantom").unwrap().dark.insert("tile".into(), Tint::Original);
        assert!(stored(&original).is_empty(), "an icon at its defaults is kept as nothing");
    }
}
