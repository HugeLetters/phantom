//! Saved themes ([ADR 0011]): named snapshots of a theme, kept in `gui.json` under
//! [`SETTING`] next to the active one, in the order they were saved ([`Saved`]). Picking one copies
//! it, or one half of it, into the current theme; the saved one changes only when it's updated
//! from the active one.
//!
//! `gui.json` holds them as a list: `[{"name": "Calm", "light": {…}, "dark": {…}}, …]`, each half
//! as the active one's. Reading it ([`read`]) repairs each theme as the active one is read, and
//! names what it reset under `saved_themes."<name>"`: a half naming no style there is, or that
//! isn't a half at all, comes back as a fresh install's half (`saved_themes."Calm".dark`); a
//! setting as [`Theme::read`] has it (`saved_themes."Calm".dark.tone`). A theme without a
//! name is dropped (`saved_themes`), and so is one named as one before it (`saved_themes."Calm"`).
//!
//! [ADR 0011]: ../../../../docs/adr/0011-look-themes.md

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::settings::file;

use super::theme::{Appearance, Stored, StoredHalf, Theme, half_label};

/// The key of the saved themes in `gui.json`.
pub const SETTING: &str = "saved_presets";

/// A saved theme's name: not blank, without spaces around it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name(String);

/// Why text can't be a new theme's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameProblem {
    Blank,
    /// A saved theme has it already.
    Taken(Name),
}

impl Name {
    /// `text`, trimmed; `None` when that's blank.
    pub fn parse(text: &str) -> Option<Name> {
        let name = text.trim();
        (!name.is_empty()).then(|| Name(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A theme kept by name.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedTheme {
    pub name: Name,
    pub theme: Theme,
}

/// One saved theme as `gui.json` keeps it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StoredSaved {
    pub name: String,
    pub light: StoredHalf,
    pub dark: StoredHalf,
}

/// The saved themes as `gui.json` keeps them.
pub fn stored(saved: &[SavedTheme]) -> Vec<StoredSaved> {
    saved
        .iter()
        .map(|s| {
            let Stored { light, dark } = s.theme.stored();
            StoredSaved { name: s.name.0.clone(), light, dark }
        })
        .collect()
}

/// The saved themes `entries` hold, each repaired as the active one is, and the names of what
/// was reset (the module's doc says which).
pub fn read(entries: &[Json]) -> (Vec<SavedTheme>, Vec<String>) {
    let mut saved: Vec<SavedTheme> = Vec::new();
    let mut reset = Vec::new();
    for entry in entries {
        let Some(name) = entry.get("name").and_then(Json::as_str).and_then(Name::parse) else {
            reset.push(SETTING.to_owned());
            continue;
        };
        let prefix = prefix(&name);
        if saved.iter().any(|s| s.name == name) {
            reset.push(prefix);
            continue;
        }
        // A half that isn't one names no style: it reads as a fresh install's, named.
        let half = |appearance: Appearance| {
            entry
                .get(appearance.key())
                .and_then(|half| serde_json::from_value::<StoredHalf>(half.clone()).ok())
                .unwrap_or(StoredHalf { style: String::new(), settings: Default::default() })
        };
        let (theme, bad) = Theme::read_as(&Stored { light: half(Appearance::Light), dark: half(Appearance::Dark) }, &prefix);
        reset.extend(bad);
        saved.push(SavedTheme { name, theme });
    }
    (saved, reset)
}

/// What the names of a theme's resets start with: `saved_themes."Calm"`, its name as JSON, so
/// any name reads back.
fn prefix(name: &Name) -> String {
    format!("{SETTING}.{}", Json::String(name.0.clone()))
}

/// What a person calls what `name`, one of [`read`]'s names, names: "Tone in Dark of Calm",
/// "Theme Calm"; `None` for a name that isn't one. This names the theme: the list's wording.
pub(super) fn reset_label(name: &str) -> Option<String> {
    match reset_parts(name)? {
        (None, _) => Some(client::display::settings::setting_label(SETTING).to_owned()),
        (Some(theme), what) => Some(client::display::settings::saved_reset(&theme, what.as_deref())),
    }
}

/// [`reset_label`] without the theme's name, which the user chose: "Tone in Dark of a saved Look
/// Theme", as the status bar's line words it.
pub(super) fn reset_line(name: &str) -> Option<String> {
    match reset_parts(name)? {
        (None, _) => Some(client::display::settings::setting_label(SETTING).to_owned()),
        (Some(_), what) => Some(client::display::settings::saved_reset_line(what.as_deref())),
    }
}

/// The theme a reset name is of (none for the whole list), and what of it.
fn reset_parts(name: &str) -> Option<(Option<String>, Option<String>)> {
    let rest = name.strip_prefix(SETTING)?;
    let Some(rest) = rest.strip_prefix('.') else {
        return rest.is_empty().then_some((None, None));
    };
    let mut stream = serde_json::Deserializer::from_str(rest).into_iter::<String>();
    let theme = stream.next()?.ok()?;
    let half = &rest[stream.byte_offset()..];
    let what = match half.strip_prefix('.') {
        Some(half) => Some(half_label(half)?),
        None if half.is_empty() => None,
        None => return None,
    };
    Some((Some(theme), what))
}

/// Keeps the list where it lasts.
type Keep = Box<dyn FnMut(&[SavedTheme])>;

/// The saved themes, each change kept through `keep`.
pub struct Saved {
    list: Vec<SavedTheme>,
    keep: Keep,
    /// The list as it was last kept, which [`Self::release`] compares with.
    kept: Vec<SavedTheme>,
    /// How many sheets are open over the list: while any is, a change is shown but not kept.
    held: usize,
}

impl Saved {
    /// The saved themes the `gui.json` at `path` keeps, each repaired ([`read`]), each change kept there.
    pub fn kept_in(path: &Path) -> Saved {
        let entries: Vec<Json> = file::read_at(path, SETTING).unwrap_or_default();
        let path = path.to_owned();
        Saved::new(read(&entries).0, move |list| file::keep_logged_at(&path, SETTING, Some(&stored(list))))
    }

    pub fn new(list: Vec<SavedTheme>, keep: impl FnMut(&[SavedTheme]) + 'static) -> Saved {
        Saved { kept: list.clone(), list, keep: Box::new(keep), held: 0 }
    }

    /// A sheet opens over the list: what it changes is kept only once [`Self::release`] ends the
    /// last sheet open.
    pub fn hold(&mut self) {
        self.held += 1;
    }

    /// A sheet closed. With none left open, the list is kept if it isn't what was kept last.
    pub fn release(&mut self) {
        self.held = self.held.saturating_sub(1);
        if self.held == 0 && self.list != self.kept {
            self.kept = self.list.clone();
            (self.keep)(&self.list);
        }
    }

    pub fn list(&self) -> &[SavedTheme] {
        &self.list
    }

    /// `text` as the name of a new theme: one no saved theme has.
    pub fn new_name(&self, text: &str) -> Result<Name, NameProblem> {
        let name = Name::parse(text).ok_or(NameProblem::Blank)?;
        match self.get(&name) {
            Some(_) => Err(NameProblem::Taken(name)),
            None => Ok(name),
        }
    }

    /// The saved theme named `name`.
    pub fn get(&self, name: &Name) -> Option<&SavedTheme> {
        self.list.iter().find(|s| s.name == *name)
    }

    /// Makes `list` the saved themes, kept; the same list again keeps nothing.
    pub fn set(&mut self, list: Vec<SavedTheme>) {
        if list != self.list {
            self.list = list;
            if self.held == 0 {
                self.kept = self.list.clone();
                (self.keep)(&self.list);
            }
        }
    }
}

impl Default for Saved {
    /// None, kept nowhere: for tests and headless runs.
    fn default() -> Saved {
        Saved::new(Vec::new(), |_| {})
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;
    use crate::style::tests::theme;

    /// A name: a few words.
    pub fn name() -> impl Strategy<Value = Name> {
        "[A-Za-z][A-Za-z0-9 .\"]{0,8}[A-Za-z0-9]".prop_map(|n| Name::parse(&n).unwrap())
    }

    /// Saved themes, their names apart.
    pub fn saved() -> impl Strategy<Value = Vec<SavedTheme>> {
        proptest::collection::btree_map(name(), theme(), 0..4)
            .prop_map(|themes| themes.into_iter().map(|(name, theme)| SavedTheme { name, theme }).collect())
    }

    fn entries(saved: &[SavedTheme]) -> Vec<Json> {
        stored(saved).into_iter().map(|s| serde_json::to_value(s).unwrap()).collect()
    }

    proptest! {
        #[test]
        fn saved_themes_read_back_what_they_keep(saved in saved()) {
            let (read, reset) = read(&entries(&saved));
            prop_assert_eq!(read, saved);
            prop_assert!(reset.is_empty());
        }

        /// A theme is read as the active one is, its resets named by it in words; one without a
        /// name, or named as one before it, is dropped, named; the others are as they were.
        #[test]
        fn a_bad_saved_theme_is_repaired_or_dropped_and_named(saved in saved(), which in 0..4usize, at in any::<prop::sample::Index>()) {
            prop_assume!(!saved.is_empty());
            let i = at.index(saved.len());
            let mut entries = entries(&saved);
            let mut expected = saved.clone();
            let name = saved[i].name.as_str().to_owned();
            let (named, words) = match which {
                0 => {
                    entries[i]["dark"]["theme"] = json!("gone");
                    expected[i].theme.dark = Theme::fresh().dark;
                    (format!("{SETTING}.{}.dark", Json::String(name.clone())), format!("Style in Dark of {name}"))
                }
                1 => {
                    entries[i]["light"]["settings"]["nonsense"] = json!(1);
                    (format!("{SETTING}.{}.light.nonsense", Json::String(name.clone())), format!("nonsense in Light of {name}"))
                }
                2 => {
                    entries[i]["name"] = json!(" ");
                    expected.remove(i);
                    (SETTING.to_owned(), "Themes".to_owned())
                }
                _ => {
                    entries.push(entries[i].clone());
                    (format!("{SETTING}.{}", Json::String(name.clone())), format!("Theme {name}"))
                }
            };
            let (read, reset) = read(&entries);
            prop_assert_eq!(read, expected);
            prop_assert_eq!(&reset, &vec![named]);
            prop_assert_eq!(reset_label(&reset[0]), Some(words));
        }
    }
}
