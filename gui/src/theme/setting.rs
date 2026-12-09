//! Theme settings: what a theme declares ([`Setting`], a key, a label and a [`Kind`] with its
//! default), the values a Theme Look holds for them ([`Values`]), and reading those from the JSON
//! `gui.json` keeps by key ([`Values::read`]). A [`Values`] always holds exactly one value of the
//! right kind for each setting its theme declares: an unknown key is dropped and a value of the
//! wrong kind is reset as it's read (to the value the reader starts from), each named, so nothing
//! past here checks again ([ADR 0011]).
//!
//! A color setting holds `None` until it's set by hand: the theme works it out then, from its
//! default or from the setting it follows ([`Kind::Color`]), and tells Settings what it came to and
//! any warning about it ([`Resolved`]). Only a color set by hand is stored.
//!
//! [ADR 0011]: ../../../../docs/adr/0011-look-presets.md

use serde::Deserialize;
use serde_json::{Map, Value as Json};

/// A setting a theme declares, which the generic settings screen shows.
#[derive(Debug, PartialEq)]
pub struct Setting {
    /// Its key in the Theme Look's settings in `gui.json`.
    pub key: &'static str,
    /// What Settings calls it: "Tone".
    pub label: &'static str,
    pub kind: Kind,
    /// The section Settings shows it in, under the section's title; none, above every section.
    pub section: Option<&'static Section>,
    /// The group of its section it's in, under the group's name ("Text"); none, ungrouped.
    pub group: Option<&'static str>,
    /// Other names a person might type for it ("radius" for Corners): the command palette matches
    /// them, and never shows them.
    pub keywords: &'static [&'static str],
}

impl Setting {
    /// A setting outside every section.
    pub const fn new(key: &'static str, label: &'static str, kind: Kind) -> Setting {
        Setting { key, label, kind, section: None, group: None, keywords: &[] }
    }

    /// Also found in the command palette by `keywords`.
    pub const fn with_keywords(mut self, keywords: &'static [&'static str]) -> Setting {
        self.keywords = keywords;
        self
    }

    /// In `section`.
    pub const fn in_section(mut self, section: &'static Section) -> Setting {
        self.section = Some(section);
        self
    }

    /// In the group `group` of its section.
    pub const fn in_group(mut self, group: &'static str) -> Setting {
        self.group = Some(group);
        self
    }
}

/// A run of a theme's settings that Settings shows under one title: "Colors", or "Every color",
/// which opens and closes.
#[derive(Debug, PartialEq)]
pub struct Section {
    /// What its header is keyed by: `<key>-section`.
    pub key: &'static str,
    pub title: &'static str,
    /// Whether it starts closed, its header opening it.
    pub folds: bool,
}

/// What a setting holds, from a small closed set, with its default. A new kind is added when a
/// theme needs one.
#[derive(Debug, PartialEq)]
#[cfg_attr(not(test), allow(dead_code, reason = "Phantom's only setting is a choice; the tests' theme has the others"))]
pub enum Kind {
    Toggle {
        default: bool,
    },
    /// One of a fixed list. `default` is one of `choices`' ids (every theme's are checked).
    Choice {
        choices: &'static [Choice],
        default: &'static str,
        /// How Settings draws it.
        show: Show,
    },
    /// A color, `None` until set by hand: then the theme's own, worked out from the setting keyed
    /// `follows` (a base color, or the derived one its rule takes), or, with none, its default (which may differ by its Tone).
    Color {
        follows: Option<&'static str>,
    },
}

/// How Settings draws a [`Kind::Choice`]: a dropdown, which suits any labels, or the options side
/// by side, which suits a couple of short ones (Light | Dark).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Dropdown,
    Segments,
}

#[derive(Debug, PartialEq)]
pub struct Choice {
    /// As `gui.json` holds it.
    pub id: &'static str,
    pub label: &'static str,
}

/// A color a person picks: sRGB bytes when it fits sRGB, else a Display P3 color. One color has
/// one spelling: a P3 color that fits sRGB is the nearest sRGB bytes ([`Rgb::display_p3`]).
///
/// Stored as `[r, g, b]`, each 0 to 255, or past sRGB as `{"display_p3": [r, g, b]}`, each 0 to 1
/// (encoded, as CSS's `color(display-p3 …)`). Text (`#rrggbb`, `color(display-p3 r g b)`) is only
/// how the hex field shows and takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "Stored", into = "Stored")]
pub enum Rgb {
    Srgb([u8; 3]),
    P3(P3),
}

/// A Display P3 color outside sRGB, each channel in ten-thousandths: what [`Rgb::display_p3`] makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct P3([u16; 3]);

/// The steps of a P3 channel: four decimals, finer than a byte's 1/255.
const P3_STEPS: f64 = 10_000.0;

impl P3 {
    /// The encoded P3 channels, 0 to 1.
    pub fn channels(self) -> [f64; 3] {
        self.0.map(|c| f64::from(c) / P3_STEPS)
    }
}

/// [`Rgb`] as `gui.json` keeps it.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum Stored {
    Srgb([u8; 3]),
    P3(StoredP3),
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredP3 {
    display_p3: [f64; 3],
}

impl TryFrom<Stored> for Rgb {
    type Error = String;

    fn try_from(stored: Stored) -> Result<Rgb, String> {
        match stored {
            Stored::Srgb(bytes) => Ok(Rgb::Srgb(bytes)),
            Stored::P3(StoredP3 { display_p3 }) => {
                Rgb::display_p3(display_p3).ok_or_else(|| format!("{display_p3:?}: each channel is 0 to 1"))
            }
        }
    }
}

impl From<Rgb> for Stored {
    fn from(rgb: Rgb) -> Stored {
        match rgb {
            Rgb::Srgb(bytes) => Stored::Srgb(bytes),
            Rgb::P3(p3) => Stored::P3(StoredP3 { display_p3: p3.channels() }),
        }
    }
}

impl Rgb {
    /// The encoded Display P3 color `channels`, each 0 to 1 (else `None`), to four decimals: the
    /// nearest sRGB bytes when those are within half a byte of it, else P3.
    pub fn display_p3(channels: [f64; 3]) -> Option<Rgb> {
        if !channels.iter().all(|c| (0.0..=1.0).contains(c)) {
            return None;
        }
        let p3 = P3(channels.map(|c| (c * P3_STEPS).round() as u16));
        let srgb = super::oklab::p3_to_srgb(p3.channels()).map(|c| (c * 255.0).round());
        Some(if srgb.iter().all(|c| (0.0..=255.0).contains(c)) { Rgb::Srgb(srgb.map(|c| c as u8)) } else { Rgb::P3(p3) })
    }

    /// `#rrggbb` or `color(display-p3 r g b)`, either case, each P3 channel a number 0 to 1;
    /// anything else is `None`.
    pub fn parse(text: &str) -> Option<Rgb> {
        let text = text.trim();
        if let Some(hex) = text.strip_prefix('#') {
            let hex = Some(hex).filter(|h| h.len() == 6 && h.is_ascii())?;
            let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
            return Some(Rgb::Srgb([byte(0)?, byte(2)?, byte(4)?]));
        }
        let lower = text.to_ascii_lowercase();
        let inner = lower.strip_prefix("color(")?.strip_suffix(')')?.trim_start().strip_prefix("display-p3")?;
        let numbers: Vec<f64> = inner
            .split_ascii_whitespace()
            .map(|n| n.parse::<f64>().ok().filter(|_| n.bytes().all(|b| b.is_ascii_digit() || b == b'.')))
            .collect::<Option<_>>()?;
        Rgb::display_p3(numbers.try_into().ok()?)
    }

    /// What the hex field shows: `#rrggbb`, or `color(display-p3 r g b)` past sRGB.
    pub fn text(self) -> String {
        match self {
            Rgb::Srgb(_) => self.hex(),
            Rgb::P3(p3) => {
                let [r, g, b] = p3.channels();
                format!("color(display-p3 {r} {g} {b})")
            }
        }
    }

    /// Its sRGB bytes: a P3 color clipped to sRGB, each channel alone (how an sRGB screen's picker
    /// places it, and the `#rrggbb` the swatch's hover gives).
    pub fn srgb(self) -> [u8; 3] {
        match self {
            Rgb::Srgb(bytes) => bytes,
            Rgb::P3(p3) => super::oklab::p3_to_srgb(p3.channels()).map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8),
        }
    }

    /// `#rrggbb` of [`srgb`](Self::srgb).
    pub fn hex(self) -> String {
        let [r, g, b] = self.srgb();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// The color as Rune holds it: linear sRGB, decoded from the sRGB bytes as Rune's `hex` does;
    /// a P3 color past sRGB has channels past 0–1 (extended), which a wide-color window shows.
    pub fn color(self) -> rune::Color {
        match self {
            Rgb::Srgb(bytes) => {
                let [r, g, b] = bytes.map(|c| super::oklab::decode(f32::from(c) / 255.0));
                rune::Color { r, g, b, a: 1.0 }
            }
            Rgb::P3(p3) => {
                let [r, g, b] = super::oklab::times(super::oklab::P3_TO_SRGB, p3.channels().map(super::oklab::decode_extended));
                rune::Color { r: r as f32, g: g as f32, b: b as f32, a: 1.0 }
            }
        }
    }

    /// Whether it's in sRGB: a P3 color never is.
    pub fn fits_srgb(self) -> bool {
        matches!(self, Rgb::Srgb(_))
    }
}

/// A value of a setting, of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Toggle(bool),
    /// The id of one of the setting's choices.
    Choice(&'static str),
    /// Set by hand, or `None`: what the theme works out ([`Resolved::color`]).
    Color(Option<Rgb>),
}

impl Kind {
    pub fn default(&self) -> Value {
        match *self {
            Kind::Toggle { default } => Value::Toggle(default),
            Kind::Choice { default, .. } => Value::Choice(default),
            Kind::Color { .. } => Value::Color(None),
        }
    }

    /// `json` as a value of this kind; `None` if it's of another kind, or not one of the choices.
    pub(crate) fn read(&self, json: &Json) -> Option<Value> {
        match self {
            Kind::Toggle { .. } => json.as_bool().map(Value::Toggle),
            Kind::Choice { choices, .. } => json.as_str().and_then(|id| choices.iter().find(|c| c.id == id)).map(|c| Value::Choice(c.id)),
            Kind::Color { .. } => Rgb::deserialize(json).ok().map(|rgb| Value::Color(Some(rgb))),
        }
    }

    /// Whether `value` is one this kind holds.
    fn holds(&self, value: &Value) -> bool {
        match (self, value) {
            (Kind::Toggle { .. }, Value::Toggle(_)) | (Kind::Color { .. }, Value::Color(_)) => true,
            (Kind::Choice { choices, .. }, Value::Choice(id)) => choices.iter().any(|c| c.id == *id),
            (Kind::Toggle { .. } | Kind::Choice { .. } | Kind::Color { .. }, _) => false,
        }
    }
}

impl Value {
    /// As `gui.json` keeps it; nothing for a color that isn't set by hand.
    fn json(self) -> Option<Json> {
        match self {
            Value::Toggle(on) => Some(Json::Bool(on)),
            Value::Choice(id) => Some(Json::String(id.to_owned())),
            Value::Color(rgb) => rgb.map(|rgb| serde_json::to_value(rgb).expect("a color is JSON")),
        }
    }

    /// What Settings compares and copies of it (a Join, the split rows): a color as it resolves
    /// (`resolved`, the setting `key` is in a look whose theme worked it out), else itself.
    pub fn shown(self, key: &str, resolved: &Resolved) -> Value {
        match self {
            Value::Color(_) => Value::Color(resolved.color(key).or(self.color())),
            Value::Toggle(_) | Value::Choice(_) => self,
        }
    }

    fn color(self) -> Option<Rgb> {
        match self {
            Value::Color(rgb) => rgb,
            Value::Toggle(_) | Value::Choice(_) => None,
        }
    }
}

/// What a theme works out of its settings for Settings to show: the color each color setting
/// comes to, and the warnings about a setting's value ("Hard to read on Surface: 3.8:1 (needs
/// 4.5:1)."), and the most warnings a setting could have, each as long as it could be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    colors: Vec<(&'static str, Rgb)>,
    warnings: Vec<(&'static str, String)>,
    room: Vec<(&'static str, String)>,
}

impl Resolved {
    /// The color setting `key` comes to.
    pub fn color(&self, key: &str) -> Option<Rgb> {
        self.colors.iter().find(|(k, _)| *k == key).map(|(_, rgb)| *rgb)
    }

    /// The warnings about setting `key`, one line each.
    pub fn warnings(&self, key: &str) -> Vec<&str> {
        self.warnings.iter().filter(|(k, _)| *k == key).map(|(_, w)| w.as_str()).collect()
    }

    pub fn set_color(&mut self, key: &'static str, rgb: Rgb) {
        self.colors.retain(|(k, _)| *k != key);
        self.colors.push((key, rgb));
    }

    /// Every warning, by the setting it's about.
    #[cfg(test)]
    pub fn every_warning(&self) -> &[(&'static str, String)] {
        &self.warnings
    }

    pub fn warn(&mut self, key: &'static str, warning: String) {
        self.warnings.push((key, warning));
    }

    /// The warnings setting `key` could have at most, each as long as it could be, whatever it's
    /// set to: what its picker is placed for, so it never moves while a drag goes.
    pub fn room(&self, key: &str) -> Vec<&str> {
        self.room.iter().filter(|(k, _)| *k == key).map(|(_, w)| w.as_str()).collect()
    }

    pub fn make_room(&mut self, key: &'static str, line: String) {
        self.room.push((key, line));
    }
}

/// One value for each setting of a theme, in the order it declares them.
#[derive(Clone, Debug, PartialEq)]
pub struct Values {
    of: &'static [Setting],
    values: Vec<Value>,
}

impl Values {
    /// Every setting at its default.
    pub fn defaults(of: &'static [Setting]) -> Values {
        Values { of, values: of.iter().map(|s| s.kind.default()).collect() }
    }

    /// The settings `json` holds, by key, over `base`, and the keys reset: one no setting has
    /// (dropped), and one whose value isn't of its kind (back to `base`'s). A missing one is
    /// `base`'s, and not named: nothing was there to reset.
    pub fn read(base: &Values, json: &Map<String, Json>) -> (Values, Vec<String>) {
        let mut values = base.clone();
        let of = base.of;
        let mut reset = Vec::new();
        for (key, value) in json {
            match of.iter().position(|s| s.key == key) {
                Some(i) => match of[i].kind.read(value) {
                    Some(value) => values.values[i] = value,
                    None => reset.push(key.clone()),
                },
                None => reset.push(key.clone()),
            }
        }
        (values, reset)
    }

    /// As `gui.json` keeps them: every setting, by key, but a color not set by hand.
    pub fn json(&self) -> Map<String, Json> {
        self.iter().filter_map(|(setting, value)| Some((setting.key.to_owned(), value.json()?))).collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static Setting, Value)> + '_ {
        self.of.iter().zip(self.values.iter().copied())
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.iter().find(|(s, _)| s.key == key).map(|(_, v)| v)
    }

    /// Sets `key` to `value`; `false`, changing nothing, when there's no such setting or the
    /// value isn't of its kind.
    pub fn set(&mut self, key: &str, value: Value) -> bool {
        let Some(i) = self.of.iter().position(|s| s.key == key && s.kind.holds(&value)) else { return false };
        self.values[i] = value;
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    /// A picked color is sRGB; `rune::Color` is linear, so it is decoded as Rune decodes a hex.
    #[test]
    fn a_picked_color_is_decoded_from_srgb() {
        let picked = Rgb::Srgb([0x2f, 0x7f, 0xe3]).color();
        assert_eq!(picked, rune::color::hex("#2f7fe3").unwrap());
        assert!(picked.r < 0.1, "0x2f as linear is 0.18, as sRGB 0.03");
    }

    /// `color` builds from the bytes what Rune's `hex` builds from their text: each channel is
    /// decoded alone, so every byte in every channel covers all 2^24 colors.
    #[test]
    fn color_agrees_with_runes_hex_for_every_byte_in_every_channel() {
        for byte in 0..=255u8 {
            for place in 0..3 {
                let mut rgb = [0x12, 0x9a, 0xf0];
                rgb[place] = byte;
                assert_eq!(Rgb::Srgb(rgb).color(), rune::color::hex(&Rgb::Srgb(rgb).hex()).unwrap(), "{rgb:?}");
            }
        }
    }

    /// A color is stored as `[r, g, b]`, as before P3 (#470); the hex string it used to be, a P3
    /// color's CSS text, a channel past its range, and anything else, is no color.
    #[test]
    fn a_color_is_stored_as_three_numbers() {
        let kind = Kind::Color { follows: None };
        assert_eq!(Value::Color(Some(Rgb::Srgb([47, 127, 227]))).json(), Some(json!([47, 127, 227])));
        assert_eq!(kind.read(&json!([47, 127, 227])), Some(Value::Color(Some(Rgb::Srgb([47, 127, 227])))));
        for bad in [
            json!("#2f7fe3"),
            json!([47, 127, 256]),
            json!([47, 127, -1]),
            json!([47, 127]),
            json!([1, 2, 3, 4]),
            json!(3),
            json!({}),
            json!(null),
            json!([1.5, 2, 3]),
            json!("color(display-p3 0 1 0)"),
            json!({"display_p3": [0, 1.01, 0]}),
            json!({"display_p3": [0, 1, -0.01]}),
            json!({"display_p3": [0, 1]}),
            json!({"display_p3": [0, 1, 0, 1]}),
            json!({"display_p3": [0, 1, 0], "alpha": 1}),
            json!({"display_p3": "0 1 0"}),
            json!({"srgb": [0, 1, 0]}),
        ] {
            assert_eq!(kind.read(&bad), None, "{bad}");
        }
    }

    /// A P3 color past sRGB is stored as `{"display_p3": [r, g, b]}`, each 0 to 1, and reads back
    /// as itself.
    #[test]
    fn a_p3_color_is_stored_as_its_channels() {
        let kind = Kind::Color { follows: None };
        let green = Rgb::display_p3([0.0, 1.0, 0.0]).unwrap();
        assert!(matches!(green, Rgb::P3(_)), "P3's green is past sRGB");
        assert_eq!(Value::Color(Some(green)).json(), Some(json!({"display_p3": [0.0, 1.0, 0.0]})));
        assert_eq!(kind.read(&json!({"display_p3": [0, 1, 0]})), Some(Value::Color(Some(green))));
        let odd = Rgb::display_p3([0.1234, 0.9876, 0.05]).unwrap();
        assert_eq!(Value::Color(Some(odd)).json(), Some(json!({"display_p3": [0.1234, 0.9876, 0.05]})));
        assert_eq!(kind.read(&json!({"display_p3": [0.12341, 0.98759, 0.05]})), Some(Value::Color(Some(odd))), "to four decimals");
    }

    /// One color, one spelling: a P3 color sRGB holds is the nearest sRGB bytes, as stored and as typed.
    #[test]
    fn a_p3_color_that_fits_srgb_is_its_srgb_bytes() {
        let kind = Kind::Color { follows: None };
        assert_eq!(kind.read(&json!({"display_p3": [1, 1, 1]})), Some(Value::Color(Some(Rgb::Srgb([255, 255, 255])))));
        assert_eq!(kind.read(&json!({"display_p3": [0, 0, 0]})), Some(Value::Color(Some(Rgb::Srgb([0, 0, 0])))));
        assert_eq!(Rgb::parse("color(display-p3 0.2 0.2 0.2)"), Some(Rgb::Srgb([51, 51, 51])));
    }

    /// A P3 color draws past sRGB, as Rune's `Color::p3` makes it, and reads back as itself; its
    /// sRGB bytes are it clipped to sRGB, each channel alone (#470).
    #[test]
    fn a_p3_color_draws_past_srgb() {
        let green = Rgb::display_p3([0.0, 1.0, 0.0]).unwrap();
        let c = green.color();
        let p3 = rune::Color::p3(0.0, 1.0, 0.0);
        for (a, b) in [(c.r, p3.r), (c.g, p3.g), (c.b, p3.b)] {
            assert!((a - b).abs() < 1e-5, "{c:?} is P3's green, {p3:?}");
        }
        assert!(c.r < 0.0 && c.g > 1.0, "past sRGB: {c:?}");
        assert_eq!(Rgb::of(c), green, "and reads back as itself");
        assert_eq!(green.srgb(), [0, 255, 0]);
        assert_eq!(green.hex(), "#00ff00");
        assert_eq!(green.text(), "color(display-p3 0 1 0)");
    }

    /// The hex field takes `#rrggbb` or CSS's `color(display-p3 r g b)`, numbers 0 to 1 only.
    #[test]
    fn the_field_takes_hex_or_a_p3_color() {
        let green = Rgb::display_p3([0.0, 1.0, 0.0]);
        for text in ["color(display-p3 0 1 0)", "  COLOR(Display-P3   0.0 1 0.00) ", "color(display-p3 0 1.0 0)"] {
            assert_eq!(Rgb::parse(text), green, "{text}");
        }
        for text in [
            "color(display-p3 0 1)",
            "color(display-p3 0 1 0 1)",
            "color(display-p3 0 1.1 0)",
            "color(display-p3 0 -1 0)",
            "color(display-p3 0 100% 0)",
            "color(display-p3 0 none 0)",
            "color(display-p3 0 1e0 0)",
            "color(srgb 0 1 0)",
            "color(display-p3 0 1 0",
            "display-p3 0 1 0",
            "#00ff0",
        ] {
            assert_eq!(Rgb::parse(text), None, "{text}");
        }
    }

    /// An old `"#rrggbb"`, and a P3 color past its range, are reset, named, to the base's color.
    #[test]
    fn an_old_hex_string_or_a_bad_p3_color_is_reset_and_named() {
        let base = Values::defaults(&SAMPLE);
        for bad in [json!("#2f7fe3"), json!({"display_p3": [0, 2, 0]}), json!("color(display-p3 0 1 0)")] {
            let (read, reset) = Values::read(&base, json!({"accent": bad}).as_object().unwrap());
            assert_eq!(read, base);
            assert_eq!(reset, ["accent"]);
        }
    }

    /// Any color: sRGB bytes, or a P3 color (one sRGB holds is its bytes).
    pub fn rgb() -> BoxedStrategy<Rgb> {
        prop_oneof![
            any::<[u8; 3]>().prop_map(Rgb::Srgb),
            [0..=10_000u16, 0..=10_000u16, 0..=10_000u16].prop_map(|c| Rgb::display_p3(c.map(|c| f64::from(c) / 10_000.0)).unwrap()),
        ]
        .boxed()
    }

    /// One setting of every kind.
    pub static SAMPLE: [Setting; 3] = [
        Setting::new("pulse", "Pulse", Kind::Toggle { default: true }),
        Setting::new(
            "shape",
            "Shape",
            Kind::Choice {
                choices: &[
                    Choice { id: "round", label: "Round" },
                    Choice { id: "square", label: "Square" },
                    Choice { id: "cut", label: "Cut" },
                ],
                default: "square",
                show: Show::Dropdown,
            },
        ),
        Setting::new("accent", "Accent", Kind::Color { follows: None }),
    ];

    /// Any value of `setting`'s kind.
    pub fn value_of(setting: &'static Setting) -> BoxedStrategy<Value> {
        match &setting.kind {
            Kind::Toggle { .. } => any::<bool>().prop_map(Value::Toggle).boxed(),
            Kind::Choice { choices, .. } => {
                proptest::sample::select(choices.iter().map(|c| c.id).collect::<Vec<_>>()).prop_map(Value::Choice).boxed()
            }
            Kind::Color { .. } => proptest::option::of(rgb()).prop_map(Value::Color).boxed(),
        }
    }

    /// `values` with every color following: what a fresh install's half has, the only base
    /// settings are read over (a color not set by hand isn't stored, so it reads as the base's).
    fn following(mut values: Values) -> Values {
        for v in &mut values.values {
            if let Value::Color(_) = v {
                *v = Value::Color(None);
            }
        }
        values
    }

    /// Values for `of`, each any of its kind.
    pub fn values_of(of: &'static [Setting]) -> impl Strategy<Value = Values> {
        of.iter().map(value_of).collect::<Vec<_>>().prop_map(move |values| Values { of, values })
    }

    /// JSON that's of no kind `setting` holds: of another kind, or a choice that isn't one.
    fn wrong_for(setting: &Setting) -> BoxedStrategy<Json> {
        let other = prop_oneof![Just(json!(null)), Just(json!(3)), Just(json!([])), Just(json!({})), "[a-z]{1,6}".prop_map(Json::String)];
        match setting.kind {
            Kind::Toggle { .. } => other.boxed(),
            // Strings that aren't a choice's id.
            Kind::Choice { .. } => prop_oneof![Just(json!(true)), Just(json!(1.5)), "x[a-z]{0,6}".prop_map(Json::String)].boxed(),
            // Anything but three bytes: a hex string (the old form) too.
            Kind::Color { .. } => prop_oneof![
                Just(json!(true)),
                Just(json!(1.5)),
                "x[a-z]{0,6}".prop_map(Json::String),
                Just(json!("#123456")),
                Just(json!([1, 2, 300]))
            ]
            .boxed(),
        }
    }

    proptest! {
        #[test]
        fn values_round_trip_through_json(values in values_of(&SAMPLE), base in values_of(&SAMPLE).prop_map(following)) {
            let (read, reset) = Values::read(&base, &values.json());
            prop_assert_eq!(read, values);
            prop_assert!(reset.is_empty());
        }

        /// Each key that's unknown or of the wrong kind is named, back to the base's value (an
        /// unknown one dropped); a missing one is the base's, unnamed; the rest are kept.
        #[test]
        fn an_unknown_key_or_a_wrong_kind_is_reset_to_the_base_and_named(
            values in values_of(&SAMPLE),
            base in values_of(&SAMPLE).prop_map(following),
            wrong in proptest::collection::btree_set(0..SAMPLE.len(), 0..=3),
            missing in proptest::collection::btree_set(0..SAMPLE.len(), 0..=3),
            unknown in proptest::collection::btree_set("[a-z]{1,4}_x", 0..3),
            junk in (wrong_for(&SAMPLE[0]), wrong_for(&SAMPLE[1]), wrong_for(&SAMPLE[2])),
        ) {
            let mut json = values.json();
            let mut expected = values.clone();
            let mut named: Vec<String> = Vec::new();
            let junk = [junk.0, junk.1, junk.2];
            for i in &missing {
                json.remove(SAMPLE[*i].key);
                expected.values[*i] = base.values[*i];
            }
            // A color not set by hand isn't stored: it reads as the base's, which follows too.
            for (i, v) in values.values.iter().enumerate() {
                if *v == Value::Color(None) {
                    expected.values[i] = base.values[i];
                }
            }
            for i in wrong.difference(&missing) {
                json.insert(SAMPLE[*i].key.into(), junk[*i].clone());
                expected.values[*i] = base.values[*i];
                named.push(SAMPLE[*i].key.into());
            }
            for key in &unknown {
                json.insert(key.clone(), json!(true));
                named.push(key.clone());
            }
            let (read, mut reset) = Values::read(&base, &json);
            reset.sort();
            named.sort();
            prop_assert_eq!(read, expected);
            prop_assert_eq!(reset, named);
        }

        /// A setting takes a value of its kind and nothing else.
        #[test]
        fn set_takes_only_a_value_of_the_settings_kind(values in values_of(&SAMPLE), i in 0..SAMPLE.len(), value in prop_oneof![
            any::<bool>().prop_map(Value::Toggle),
            prop_oneof![Just("round"), Just("square"), Just("cut"), Just("oval")].prop_map(Value::Choice),
            proptest::option::of(rgb()).prop_map(Value::Color),
        ]) {
            let mut set = values.clone();
            let took = set.set(SAMPLE[i].key, value);
            prop_assert_eq!(took, SAMPLE[i].kind.holds(&value));
            let mut expected = values.clone();
            if took {
                expected.values[i] = value;
            }
            prop_assert_eq!(set, expected);
        }

        /// What the field shows of a color reads back as it, in either case.
        #[test]
        fn a_color_reads_back_from_its_text(rgb in rgb()) {
            prop_assert_eq!(Rgb::parse(&rgb.text()), Some(rgb));
            prop_assert_eq!(Rgb::parse(&rgb.text().to_uppercase()), Some(rgb));
        }

        /// A color reads back from what's stored of it: `[r, g, b]` for sRGB, as ever.
        #[test]
        fn a_color_reads_back_from_its_json(rgb in rgb()) {
            let json = serde_json::to_value(rgb).unwrap();
            prop_assert_eq!(json.is_array(), matches!(rgb, Rgb::Srgb(_)));
            prop_assert_eq!(serde_json::from_value::<Rgb>(json).unwrap(), rgb);
        }

        /// Every sRGB color, given as P3, is its own bytes: one color, one spelling.
        #[test]
        fn every_srgb_color_as_p3_is_its_bytes(bytes in any::<[u8; 3]>()) {
            let p3 = super::super::oklab::srgb_to_p3(bytes.map(|b| f64::from(b) / 255.0));
            prop_assert_eq!(Rgb::display_p3(p3.map(|c| c.clamp(0.0, 1.0))), Some(Rgb::Srgb(bytes)));
            prop_assert_eq!(serde_json::from_value::<Rgb>(json!({"display_p3": p3.map(|c| c.clamp(0.0, 1.0))})).unwrap(), Rgb::Srgb(bytes));
        }

        /// A P3 color is past sRGB: drawn as it is for now, it's clipped.
        #[test]
        fn a_p3_color_is_past_srgb(rgb in rgb()) {
            if let Rgb::P3(p3) = rgb {
                let srgb = super::super::oklab::p3_to_srgb(p3.channels()).map(|c| (c * 255.0).round());
                prop_assert!(srgb.iter().any(|c| !(0.0..=255.0).contains(c)), "{rgb:?} as sRGB is {srgb:?}");
            }
        }
    }
}
